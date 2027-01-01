// SUB, SNAP, DELTA, END and CREDIT (SHAPES 7.6), beyond the golden files: each form round trips,
// each refusal by name, in wire's order, and a DELTA's must-understand record under `subscribe.42`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Why } from '../src/codec/num.ts'
import { type EntryAt, type SlotAt } from '../src/codec/cursor.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { switchOff, switchAllOn, offHits } from '../src/rule.ts'
import { type Sub, type Snap, type End, type LogRead, LOG, LOG_READ, ONE_READ, PARTITION, STATE, WHOLE, putSub, putEnd, putCredit, readSub, readSnap, readDelta, readEnd } from '../src/codec/flow.ts'
import { again, hex, bytes, putRefuses, refuses, write } from './bytes.ts'
import { type DeltaOut, putDelta, putRecord, putSnap, readCredit } from './server-half.ts'

const R = new Uint8Array(16).fill(7)
const at = (slot: number, epoch: number, seq: number): SlotAt => ({ slot, at: { epoch, seq } })
const entry = (epoch: number, index: number, count = 0): EntryAt => ({ epoch, index, count })

test('SUB: every selector and mode slice 1 reads round trips; the rest are refused', () => {
  const sub = (over: Partial<Sub>): Sub => ({ sub: 1, resource: R, selector: WHOLE, mode: STATE, group: 0, cursor: [], key: null, ...over })
  for (const s of [
    sub({}), sub({ at: entry(1, 300), group: 65535, sub: 2 ** 53 - 1 }),
    sub({ selector: ONE_READ, key: ['u1'] }), sub({ selector: ONE_READ, key: [7] }), sub({ selector: ONE_READ, key: ['eu', 7] }),
    sub({ mode: LOG, cursor: [at(7, 0, 300)] }),
    sub({ selector: PARTITION, key: ['eu'] }), sub({ selector: PARTITION, key: ['eu'], cursor: [at(4095, 2, 9)] }),
    // A one-time read's cursor may name many slots; only a partition's link holds one at most.
    sub({ selector: ONE_READ, key: ['u1'], cursor: [at(3, 0, 1), at(9, 0, 1)] }),
    sub({ selector: ONE_READ, key: ['u1'], cursor: [at(3, 0, 1)], fresh: true }),
    sub({ selector: PARTITION, key: ['eu'], cursor: [at(3, 0, 1)], word: true }),
    sub({ at: entry(0, 300), word: true }),
  ]) assert.deepEqual(again(putSub, readSub, s), s)
  const cases: [Sub, Why, string][] = [
    [sub({ selector: 4 }), 'BadCode', 'selector 4'],
    [sub({ selector: PARTITION, key: ['eu'], mode: LOG }), 'BadCode', 'a partition\'s link in log mode'],
    [sub({ selector: PARTITION, key: ['eu'], cursor: [at(3, 0, 1), at(9, 0, 1)] }), 'BadCursor', 'a partition\'s cursor of two slots'],
    [sub({ selector: PARTITION, key: ['eu', 7], cursor: [at(3, 0, 1), at(9, 0, 1)] }), 'BadCursor', 'a cursor of two slots before a key of two steps, as wire reads them'],
    [sub({ selector: PARTITION, key: ['eu', 7] }), 'BadCount', 'a partition\'s key of two steps'],
    // The cursor's own checks come first: its count of slots is checked once every slot is put.
    [sub({ selector: PARTITION, key: ['eu'], cursor: [at(3, 0, 1), at(4096, 0, 1)] }), 'BadSlot', 'a second slot of 4,096 before a cursor of two slots'],
    [sub({ selector: PARTITION, key: ['eu'], cursor: [at(3, 0, 1), at(1.5, 0, 1)] }), 'Unencodable', 'a second slot that is no u16 before a cursor of two slots'],
    [sub({ selector: PARTITION, key: ['eu'], cursor: [at(9, 0, 1), at(3, 0, 1)] }), 'BadCursor', 'a falling cursor of two slots'],
    [sub({ selector: PARTITION, cursor: [at(3, 0, 1), at(9, 0, 1)] }), 'BadCursor', 'a cursor of two slots before a missing key'],
    [sub({ sub: 2 ** 53, selector: PARTITION, key: ['eu'], cursor: [at(3, 0, 1), at(9, 0, 1)] }), 'BadCursor', 'wire\'s BadCursor before UnsafeNumber'],
    [sub({ selector: PARTITION }), 'Unencodable', 'a partition\'s link with no key'],
    [sub({ selector: PARTITION, key: ['eu', 7] }), 'BadCount', 'a partition\'s key of two steps'],
    [sub({ selector: ONE_READ, key: ['eu', 7, 'a'] }), 'BadCount', 'a one-time read\'s key of three steps'],
    // A whole resource's link starts at an entry of its group's log, read whole; a partition's and a read's at slots.
    [sub({ cursor: [at(3, 0, 1)] }), 'BadCursor', 'a whole resource\'s cursor of slots'],
    [sub({ at: entry(0, 300, 2) }), 'BadCount', 'a whole resource\'s link from inside an entry'],
    [sub({ at: entry(0, 0, 2) }), 'BadCount', 'a count of records of no entry'],
    [sub({ at: entry(0, 2 ** 47) }), 'SeqTooBig', 'an index past its split'],
    [sub({ at: entry(0, 300), cursor: [at(3, 0, 1)] }), 'Unencodable', 'slots beside a place in the group\'s log'],
    [sub({ selector: PARTITION, key: ['eu'], at: entry(0, 300) }), 'BadFlags', 'an entry on a partition\'s link'],
    [sub({ selector: ONE_READ, key: ['u1'], at: entry(0, 300) }), 'BadFlags', 'an entry on a one-time read'],
    [sub({ mode: LOG, at: entry(0, 300) }), 'BadFlags', 'an entry on a deriver\'s link'],
    [sub({ mode: 3 }), 'BadCode', 'mode 3'],
    [sub({ selector: ONE_READ, mode: LOG, key: ['u1'] }), 'BadCode', 'a one-time read in log mode'],
    [sub({ selector: 256 }), 'Unencodable', 'selector 256'],
    [sub({ group: 65536 }), 'Unencodable', 'group 65,536'],
    [sub({ key: ['u1'] }), 'Unencodable', 'a key on a whole resource'],
    [sub({ selector: ONE_READ }), 'Unencodable', 'a one-time read with no key'],
    [sub({ selector: ONE_READ, key: [] }), 'EmptyKey', 'an empty key'],
    [sub({ cursor: [at(9, 0, 1), at(3, 0, 1)] }), 'BadCursor', 'slots that fall'],
    [sub({ sub: 2 ** 53 }), 'UnsafeNumber', 'a sub number past 2^53'],
    [sub({ sub: 2 ** 53, selector: 4 }), 'BadCode', 'wire\'s name before UnsafeNumber'],
    [sub({ fresh: true }), 'BadFlags', 'a whole resource asked fresh'],
    [sub({ selector: PARTITION, key: ['eu'], fresh: true }), 'BadFlags', 'a partition\'s link asked fresh'],
    [sub({ sub: 2 ** 53, mode: LOG, fresh: true }), 'BadFlags', 'a log asked fresh, before UnsafeNumber'],
    [sub({ selector: ONE_READ, key: ['u1'], cursor: [at(3, 0, 1)], word: true }), 'BadFlags', 'a one-time read that asks the word'],
    [sub({ mode: LOG, cursor: [at(3, 0, 1)], word: true }), 'BadFlags', 'a deriver\'s link that asks the word'],
    [sub({ word: true }), 'BadCursor', 'the word asked with no place'],
    [sub({ selector: ONE_READ, key: ['u1'], past: true }), 'BadFlags', 'a one-time read that is a past\'s'],
    [sub({ past: true }), 'BadFlags', 'a whole resource\'s link that is a past\'s'],
    [sub({ selector: PARTITION, key: ['eu'], word: true }), 'BadCursor', 'the word asked with no place, on a partition'],
  ]
  for (const [s, why, what] of cases) putRefuses(putSub, s, why, what)
  // The read: the selector and mode, then the cursor, then the key, then nothing after.
  const body = (selmode: string, rest: string): Uint8Array => bytes('01' + '07'.repeat(16) + selmode + '0000' + rest)
  refuses(() => readSub(0, body('0401', '00')), 'BadCode')
  refuses(() => readSub(0, body('0302', '00' + '0101027531')), 'BadCode')
  // Flag bit 0, fresh, beside a one-time read alone; bit 1, a place in the group's log, beside a whole's link or a log read; bit 2, the word, beside a live link with a place; no other bit.
  refuses(() => readSub(2, body('0301', '00' + '0101027531')), 'BadFlags')
  for (const [selmode, rest] of [['0101', '00'], ['0102', '00'], ['0201', '00' + '0101027531'], ['0402', '00' + '00000000']] as const) {
    readSub(0, body(selmode, rest))
    refuses(() => readSub(1, body(selmode, rest)), 'BadFlags')
  }
  refuses(() => readSub(8, body('0101', '00')), 'BadFlags')
  refuses(() => readSub(4, body('0101', '00')), 'BadCursor')
  refuses(() => readSub(4, body('0102', '00')), 'BadFlags')
  assert.equal(readSub(6, body('0101', '00ac02' + '00')).word, true)
  assert.deepEqual(readSub(2, body('0101', '00ac02' + '00')).at, entry(0, 300))
  refuses(() => readSub(2, body('0101', '00ac02' + '02')), 'BadCount')
  refuses(() => readSub(2, body('0101', '00ac02')), 'PastEnd')
  for (const selmode of ['0102', '0201', '0301']) refuses(() => readSub(2, body(selmode, '00ac02' + '00')), 'BadFlags')
  refuses(() => readSub(0, body('0202', '00' + '0101027531')), 'BadCode')
  // A partition's link (selector 2): a cursor of one slot at most, checked as it is read, before
  // the key, as wire checks it; a one-time read's cursor may name many.
  const two = '02' + '0300' + '0007' + '0900' + '0001'
  assert.deepEqual(readSub(0, body('0201', '01' + '0300' + '0007' + '0101027531')).key, ['u1'])
  assert.equal(readSub(0, body('0301', two + '0101027531')).cursor.length, 2)
  refuses(() => readSub(0, body('0201', two + '0101027531')), 'BadCursor')
  refuses(() => readSub(0, body('0201', two + '00')), 'BadCursor')
  refuses(() => readSub(0, body('0201', two + '02' + '01027531' + '0207')), 'BadCursor')
  refuses(() => readSub(0, body('0201', two)), 'BadCursor')
  // The cursor's own checks come first, as wire reads every slot before it counts them.
  refuses(() => readSub(0, body('0201', '02' + '0300' + '0007' + '09')), 'PastEnd')
  refuses(() => readSub(0, body('0201', '02' + '0300' + '0007' + '0010' + '0001' + '0101027531')), 'BadSlot')
  refuses(() => readSub(0, body('0201', '02' + '0900' + '0007' + '0300' + '0001' + '0101027531')), 'BadCursor')
  refuses(() => readSub(0, body('0201', '00' + '00')), 'EmptyKey')
  refuses(() => readSub(0, body('0201', '00' + '02' + '01027531' + '0207')), 'BadCount')
  refuses(() => readSub(0, body('0201', '00' + '0101027531' + '00')), 'Trailing')
  refuses(() => readSub(0, write((w) => { w.varintBig(2n ** 53n); w.raw(body('0201', two + '0101027531').subarray(1)) })), 'BadCursor')
  refuses(() => readSub(0, body('0301', '00' + '00')), 'EmptyKey')
  assert.deepEqual(readSub(0, body('0301', '00' + '02' + '01027531' + '0207')).key, ['u1', 7], 'one row of a room')
  refuses(() => readSub(0, body('0301', '00' + '02' + '01027531' + '0207' + '00')), 'Trailing')
  refuses(() => readSub(0, body('0301', '00' + '03' + '01027531' + '0207' + '0207')), 'BadCount')
  refuses(() => readSub(0, body('0301', '00' + '03' + '01027531' + '0207' + '0207' + '00')), 'BadCount')
  refuses(() => readSub(0, body('0101', '00' + '00')), 'Trailing')
  refuses(() => readSub(0, body('0101', '02' + '0300' + '0007' + '0300' + '0008')), 'BadCursor')
  refuses(() => readSub(0, write((w) => { w.varintBig(2n ** 53n); w.raw(body('0101', '00').subarray(1)) })), 'UnsafeNumber')
  refuses(() => readSub(0, write((w) => { w.varintBig(2n ** 53n); w.raw(body('0101', '00' + '00').subarray(1)) })), 'Trailing')
  refuses(() => readSub(0, write((w) => { w.varintBig(2n ** 53n); w.raw(body('0301', '00' + '00').subarray(1)) })), 'EmptyKey')
})

test('SUB: a log read (selector 4) round trips with each start and end; its refusals by wire\'s names, in its order', () => {
  const log = (over: Partial<LogRead>): LogRead => ({ rows: ['eu'], path: [], start: { kind: 'place' }, end: { kind: 'never' }, ...over })
  const sub = (l: LogRead, over: Partial<Sub> = {}): Sub => ({ sub: 1, resource: R, selector: LOG_READ, mode: LOG, group: 0, cursor: [], key: null, log: l, ...over })
  const placed = { cursor: [at(655, 0, 12)] }
  for (const s of [
    sub(log({})), sub(log({ rows: [] })), sub(log({ rows: ['eu', 7], path: ['name', 0] })), sub(log({}), placed),
    sub(log({ start: { kind: 'earliest' }, end: { kind: 'place', place: [] } })),
    sub(log({ start: { kind: 'version', version: { epoch: 1, seq: 9 } }, end: { kind: 'version', version: { epoch: 1, seq: 20 } } })),
    sub(log({ start: { kind: 'back', count: 5 }, end: { kind: 'place', place: [at(655, 0, 40)] } }), placed),
    sub(log({ start: { kind: 'back', count: 2 ** 53 - 1 } })),
    sub(log({ rows: [], start: { kind: 'time', ms: 1767000000000 }, end: { kind: 'time', ms: 1767003600000 } })),
    sub(log({ rows: [], start: { kind: 'earliest' } }), { group: 1, sub: 2 ** 53 - 1 }),
    // What the root's reader has seen: now's floor, as its start and as its end.
    sub(log({ rows: [] }), placed), sub(log({ rows: [], start: { kind: 'earliest' }, end: { kind: 'place', place: [at(655, 0, 40), at(700, 0, 1)] } })),
    // A whole's place, given to the root or a row, as a start and as an end.
    sub(log({ rows: [], end: { kind: 'entry', at: entry(0, 301, 2) } }), { at: entry(0, 300, 5) }), sub(log({ end: { kind: 'entry', at: entry(1, 9) } }), { at: entry(0, 300) }),
    // A past's (spec/PAST.md pick 9), its end of none where its start is.
    sub(log({ rows: ['eu', 7], start: { kind: 'version', version: { epoch: 0, seq: 12 } } }), { past: true }), sub(log({ path: ['name'], end: { kind: 'place', place: [] } }), { ...placed, past: true }),
  ]) assert.deepEqual(again(putSub, readSub, s), s)
  const cases: [Sub, Why, string][] = [
    [sub(log({ rows: [], start: { kind: 'earliest' } }), { past: true }), 'EmptyKey', 'a past of the root'],
    [sub(log({ rows: [], start: { kind: 'back', count: 3 } }), { past: true }), 'BadCode', 'a count back on the root, before the past of it'],
    [sub(log({}), { mode: STATE }), 'BadCode', 'a log read in state mode'],
    [sub(log({}), { selector: 5 }), 'BadCode', 'selector 5'],
    [sub(log({ rows: [], start: { kind: 'back', count: 3 } })), 'BadCode', 'a count back on the root'],
    [sub(log({ rows: [], start: { kind: 'version', version: { epoch: 0, seq: 3 } } })), 'BadCode', 'a version on the root'],
    [sub(log({ rows: [], end: { kind: 'version', version: { epoch: 0, seq: 3 } } })), 'BadCode', 'an end at a version on the root'],
    [sub(log({ start: { kind: 'earliest' } }), placed), 'BadCursor', 'a place beside earliest'],
    [sub(log({ start: { kind: 'version', version: { epoch: 0, seq: 3 } } }), placed), 'BadCursor', 'a place beside a version'],
    [sub(log({ start: { kind: 'time', ms: 5 } }), placed), 'BadCursor', 'a place beside a time'],
    [sub(log({ start: { kind: 'back', count: 3 } }), { at: entry(0, 300) }), 'BadCursor', 'an entry beside a count back'],
    [sub(log({ end: { kind: 'entry', at: entry(0, 0, 1) } })), 'BadCount', 'an end inside no entry'],
    [sub(log({}), { at: entry(0, 300, 2 ** 53) }), 'UnsafeNumber', 'a count of records past 2^53'],
    // A version on the root is BadCode before the place beside it is BadCursor.
    [sub(log({ rows: [], start: { kind: 'version', version: { epoch: 0, seq: 3 } } }), placed), 'BadCode', 'a version on the root, beside a place'],
    [sub(log({ start: { kind: 'back', count: 0 } })), 'BadCount', 'a count back of 0'],
    [sub(log({ rows: ['eu', 7, 'x'] })), 'BadCount', 'a lens of three row steps'],
    [sub(log({ rows: [], path: ['name'] })), 'EmptyKey', 'a field path on the root'],
    [sub(log({ rows: ['eu', 7, 'x'], path: ['name'] })), 'BadCount', 'three row steps before the field path'],
    [sub(log({ end: { kind: 'place', place: [at(9, 0, 1), at(3, 0, 1)] } })), 'BadCursor', 'an end place that falls'],
    [sub(log({ start: { kind: 'back', count: 1.5 } })), 'Unencodable', 'a count back of 1.5'],
    [sub(log({ start: { kind: 'later' } as unknown as LogRead['start'] })), 'Unencodable', 'a start of no kind'],
    [sub(log({ end: { kind: 'later' } as unknown as LogRead['end'] })), 'Unencodable', 'an end of no kind'],
    [sub(log({}), { key: ['eu'] }), 'Unencodable', 'a key beside a log read'],
    [sub(null as unknown as LogRead), 'Unencodable', 'a log read with no body'],
    [{ ...sub(log({})), selector: WHOLE }, 'Unencodable', 'a log read\'s body on selector 1'],
    [sub(log({ start: { kind: 'back', count: 2 ** 53 } })), 'UnsafeNumber', 'a count back past 2^53'],
    [sub(log({ end: { kind: 'time', ms: 2 ** 53 } })), 'UnsafeNumber', 'an end time past 2^53'],
    [sub(log({ start: { kind: 'back', count: 2 ** 53 }, end: { kind: 'place', place: [at(9, 0, 1), at(3, 0, 1)] } })), 'BadCursor', 'an end place that falls, after a count back past 2^53'],
  ]
  for (const [s, why, what] of cases) putRefuses(putSub, s, why, what)
  // The read, in wire's order: the lens, the start's code, then its operand, the end, nothing after.
  const body = (cursor: string, rest: string): Uint8Array => bytes('01' + '07'.repeat(16) + '0402' + '0000' + cursor + rest)
  const eu = '0101026575' + '00'
  const place = '01' + '8f02' + '000c'
  assert.deepEqual(readSub(0, body('00', eu + '00' + '00')).log, log({}))
  refuses(() => readSub(0, body('00', '00' + '00' + '0305' + '00')), 'BadCode')
  refuses(() => readSub(0, body('00', '00' + '00' + '00' + '02' + '0003')), 'BadCode')
  refuses(() => readSub(0, body('00', eu + '05' + '00')), 'BadCode')
  refuses(() => readSub(0, body('00', eu + '00' + '05')), 'BadCode')
  assert.deepEqual(readSub(0, body('00', eu + '00' + '04' + '00ac02' + '05')).log?.end, { kind: 'entry', at: entry(0, 300, 5) })
  refuses(() => readSub(0, body(place, eu + '01' + '00')), 'BadCursor')
  refuses(() => readSub(0, body(place, eu + '0400' + '00')), 'BadCursor')
  refuses(() => readSub(0, body('00', eu + '0300' + '00')), 'BadCount')
  refuses(() => readSub(0, body('00', '03' + '01026575' + '0207' + '010178' + '00' + '00' + '00')), 'BadCount')
  refuses(() => readSub(0, body('00', '00' + '01' + '01046e616d65' + '00' + '00')), 'EmptyKey')
  refuses(() => readSub(0, body('00', eu + '00' + '01' + '02' + '0900' + '0001' + '0300' + '0001')), 'BadCursor')
  refuses(() => readSub(0, body('00', eu + '00' + '00' + '00')), 'Trailing')
  refuses(() => readSub(0, body('00', eu + '00')), 'PastEnd')
  refuses(() => readSub(0, body('00', eu + '03' + 'ffffffffffffffff7f' + '00')), 'UnsafeNumber')
  refuses(() => readSub(0, body('00', eu + '03' + 'ffffffffffffffff7f' + '00' + '00')), 'Trailing')
  refuses(() => readSub(0, body('00', eu + '03' + 'ffffffffffffffff7f' + '01' + '02' + '0900' + '0001' + '0300' + '0001')), 'BadCursor')
})

test('CREDIT: the link\'s and a log reader\'s round trip; a number past 2^53 is refused at the end', () => {
  for (const c of [{ sub: 0, bytes: 0 }, { sub: 0, bytes: 1 << 20 }, { sub: 9, bytes: 1 << 20 }, { sub: 2 ** 53 - 1, bytes: 2 ** 53 - 1 }]) {
    assert.deepEqual(again((w, v: typeof c) => putCredit(w, v.sub, v.bytes), (_, b) => readCredit(b), c), c)
  }
  putRefuses((w, v: number) => putCredit(w, v, 1), 2 ** 53, 'UnsafeNumber', 'a sub number past 2^53')
  putRefuses((w, v: number) => putCredit(w, 1, v), 2 ** 53, 'UnsafeNumber', 'a count of bytes past 2^53')
  putRefuses((w, v: number) => putCredit(w, v, 1), -1, 'Unencodable', 'a sub number of -1')
  refuses(() => readCredit(bytes('09')), 'PastEnd')
  refuses(() => readCredit(bytes('09' + '01' + '00')), 'Trailing')
  refuses(() => readCredit(write((w) => { w.varintBig(2n ** 53n); w.u8(1) })), 'UnsafeNumber')
  refuses(() => readCredit(write((w) => { w.varintBig(2n ** 53n); w.u8(1); w.u8(0) })), 'Trailing')
})

test('SNAP: each part round trips; the place rides with the last part alone', () => {
  const snap = (over: Partial<Snap>): Snap => ({ sub: 1, first: true, last: true, cut: false, place: [at(3, 0, 7)], at: null, piece: null, rows: [], head: null, ...over })
  const big = { text: 'x'.repeat(300), list: Array.from({ length: 70 }, (_, i) => i) }
  for (const s of [
    snap({}), snap({ first: false, last: false, place: null, rows: [{ key: ['u2'], version: { epoch: 1, seq: 3 }, value: null }] }),
    snap({ rows: [{ key: ['u1'], version: { epoch: 0, seq: 7 }, value: { a: 1 } }, { key: ['#groups', 7], version: { epoch: 0, seq: 1 }, value: undefined }] }),
    snap({ first: false, rows: [{ key: ['big'], version: { epoch: 0, seq: 9 }, value: big }] }),
    // A whole's says its entry, and names the slots something was written to, which may be none.
    snap({ at: entry(1, 300) }), snap({ at: entry(0, 0), place: [] }),
    // A row cut across parts (SHAPES question 27): its head ends a part flagged cut, its pieces
    // begin the next ones, flagged piece; a piece alone is flagged both.
    snap({ last: false, cut: true, place: null, rows: [{ key: ['u1'], version: { epoch: 0, seq: 7 }, value: 1 }], head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 12, piece: bytes('070a616263') } }),
    snap({ last: false, cut: true, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 2 ** 26, piece: bytes('07') } }),
    snap({ first: false, last: false, cut: true, place: null, piece: bytes('64656667') }),
    snap({ first: false, piece: bytes('68696a') }),
    snap({ first: false, last: false, cut: true, place: null, piece: bytes('68'), rows: [{ key: ['u2'], version: { epoch: 1, seq: 3 }, value: null }], head: { key: ['u4'], version: { epoch: 1, seq: 4 }, whole: 3, piece: bytes('0101') } }),
  ]) assert.deepEqual(again(putSnap, readSnap, s), s)
  const cases: [Snap, Why, string][] = [
    [snap({ place: null }), 'Unencodable', 'a last part with no place'],
    [snap({ last: false }), 'Unencodable', 'a place on a part that is not the last'],
    [snap({ place: [] }), 'BadCursor', 'an empty place'],
    [snap({ last: false, place: null, at: entry(0, 300) }), 'BadFlags', 'an entry on a part that is not the last'],
    [snap({ rows: [{ key: [], version: { epoch: 0, seq: 1 }, value: 1 }] }), 'EmptyKey', 'a row with no key'],
    [snap({ rows: [{ key: ['u1'], version: { epoch: 0, seq: 2 ** 47 }, value: 1 }] }), 'SeqTooBig', 'a version past its split'],
    [snap({ rows: [{ key: ['u1'], version: { epoch: 0, seq: 1 }, value: 'a\ud800' }] }), 'NotUtf8', 'a lone surrogate'],
    [snap({ first: 1 as unknown as boolean }), 'Unencodable', 'a part that is not true or false'],
    [snap({ last: false, place: null }), 'BadCount', 'a part of no row that is not the last'],
    [snap({ first: false, last: false, place: null }), 'BadCount', 'a middle part of no row'],
    [snap({ sub: 2 ** 53 }), 'UnsafeNumber', 'a sub number past 2^53'],
    [snap({ sub: 2 ** 53, rows: [{ key: ['u1'], version: { epoch: 0, seq: 1 }, value: 'a\ud800' }] }), 'NotUtf8', 'a lone surrogate, with a sub number past 2^53'],
    [snap({ sub: 2 ** 53, last: false, place: null }), 'BadCount', 'a part of no row, with a sub number past 2^53'],
    [snap({ piece: bytes('61') }), 'BadFlags', 'a first part with a piece'],
    [snap({ first: false, cut: true, piece: bytes('61') }), 'BadFlags', 'a last part that ends inside a row'],
    [snap({ last: false, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 12, piece: bytes('07') } }), 'Unencodable', 'a cut row on a part not flagged cut'],
    [snap({ last: false, cut: true, place: null, rows: [{ key: ['u1'], version: { epoch: 0, seq: 7 }, value: 1 }] }), 'Unencodable', 'a cut part whose last row is whole'],
    [snap({ first: false, last: false, cut: true, place: null }), 'BadCount', 'a cut part of no row and no piece'],
    [snap({ first: false, last: false, place: null, piece: new Uint8Array(0) }), 'BadLength', 'a piece of no byte'],
    [snap({ last: false, cut: true, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 12, piece: new Uint8Array(0) } }), 'BadLength', 'a first piece of no byte'],
    [snap({ last: false, cut: true, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 2, piece: bytes('0701') } }), 'BadLength', 'a first piece as long as its row'],
    [snap({ last: false, cut: true, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 2 ** 26 + 1, piece: bytes('07') } }), 'TooBig', 'a row past 64 MiB'],
    [snap({ last: false, cut: true, place: null, head: { key: ['u3'], version: { epoch: 0, seq: 9 }, whole: 2 ** 53, piece: bytes('07') } }), 'TooBig', 'a row of 2^53 bytes, as the read names it'],
  ]
  for (const [s, why, what] of cases) putRefuses(putSnap, s, why, what)
  // The read: the format, the place on the last part, the count of rows (a u32), then each
  // row's key, version and one value.
  const keyVersion = '01' + '01' + '02' + '7531' + '0007'
  const one = '01000000'
  refuses(() => readSnap(3, bytes('01' + '0200' + '01' + '0300' + '0007' + '00000000')), 'BadCode')
  refuses(() => readSnap(3, bytes('01' + '0100' + '00' + '00000000')), 'BadCursor')
  refuses(() => readSnap(0, bytes('01' + '0100' + one + '00' + '0007' + '0101')), 'EmptyKey')
  refuses(() => readSnap(0, bytes('01' + '0100' + one + keyVersion + '03' + '0101' + '01')), 'Trailing')
  refuses(() => readSnap(0, bytes('01' + '0100' + one + keyVersion + '01' + '00')), 'BadTag')
  refuses(() => readSnap(0, bytes('01' + '0100' + one + keyVersion + '02' + '0b00')), 'MustUnderstand')
  refuses(() => readSnap(0, bytes('01' + '0100' + one + keyVersion + '05' + '01')), 'PastEnd')
  for (const flags of [16, 32]) refuses(() => readSnap(flags, bytes('01' + '0100' + '00000000')), 'BadFlags')
  // A cut or a piece (bits 2, 3): wire's order, the flags before the body.
  refuses(() => readSnap(9, bytes('')), 'BadFlags')
  refuses(() => readSnap(6, bytes('')), 'BadFlags')
  refuses(() => readSnap(4, bytes('01' + '0100' + '00000000')), 'BadCount')
  refuses(() => readSnap(8, bytes('01' + '0100' + '00000000' + '00')), 'BadLength')
  refuses(() => readSnap(5, bytes('01' + '0100' + one + keyVersion + '808080808001' + '0107')), 'TooBig')
  // A piece's length is judged before its bytes are taken: one as long as its row is BadLength
  // though the body ends early; a shorter one that runs past the body is PastEnd.
  refuses(() => readSnap(5, bytes('01' + '0100' + one + keyVersion + '02' + '0207')), 'BadLength')
  refuses(() => readSnap(5, bytes('01' + '0100' + one + keyVersion + '04' + '0307')), 'PastEnd')
  refuses(() => readSnap(8, bytes('01' + '0100' + '00000000' + '0561')), 'PastEnd')
  // TooBig comes right after the whole length, before the piece is read; an empty leading
  // piece is BadLength before the rows are read.
  refuses(() => readSnap(5, bytes('01' + '0100' + one + keyVersion + '81808020')), 'TooBig')
  refuses(() => readSnap(5, bytes('01' + '0100' + one + keyVersion + '8180802000')), 'TooBig')
  refuses(() => readSnap(8, bytes('01' + '0100' + one + '00')), 'BadLength')
  refuses(() => readSnap(0, bytes('01' + '0100' + '00000000')), 'BadCount')
  refuses(() => readSnap(1, bytes('01' + '0100' + '00000000')), 'BadCount')
  refuses(() => readSnap(0, bytes('01' + '0100' + '000000')), 'PastEnd')
  assert.equal(readSnap(3, bytes('01' + '0100' + '01' + '0300' + '0007' + '00000000')).rows.length, 0)
  assert.equal(readSnap(0, bytes('01' + '0100' + one + keyVersion + '01' + '01')).rows.length, 1)
  // A sub number of 2^53: refused UnsafeNumber, once a trailing byte and a row's fault are named.
  const wide = (rest: string): Uint8Array => write((w) => { w.varintBig(2n ** 53n); w.raw(bytes('0100' + rest)) })
  refuses(() => readSnap(0, wide(one + keyVersion + '01' + '01')), 'UnsafeNumber')
  refuses(() => readSnap(0, wide(one + keyVersion + '01' + '01' + '00')), 'Trailing')
  refuses(() => readSnap(0, wide(one + keyVersion + '01' + '00')), 'BadTag')
  refuses(() => readSnap(0, wide(one + keyVersion + '02' + '0b00')), 'MustUnderstand')
})

const rec = (seq: number, value: unknown = 'ab'): LogRecord => ({
  seq, more: new Uint8Array(0), tail: new Uint8Array(0),
  body: { kind: 'change', numbers: { stream: 9n, number: 3, floor: 2 }, change: { type: 'update', rows: ['u1'], path: ['name'], at: null, value } },
})
const DERIVER = (1n << 63n) | 7n
const bareMark = (seq: number, number: bigint): LogRecord => ({
  seq, more: new Uint8Array(0), tail: new Uint8Array(0), body: { kind: 'mark', numbers: { mark: true, stream: DERIVER, number, floor: number }, slot: 9 },
})

test('DELTA: runs of records round trip, a deriver\'s marks among them', () => {
  const delta = (over: Partial<DeltaOut>): DeltaOut => ({ sub: 1, touched: [at(3, 0, 7)], whole: false, runs: [{ timeStep: 1700000000000, index: 0, records: [rec(5)] }], ...over })
  for (const d of [
    delta({}),
    delta({ touched: [at(0, 0, 1), at(4095, 2, 2 ** 47 - 1)], runs: [{ timeStep: 0, index: 0, records: [rec(4)] }, { timeStep: 12, index: 0, records: [rec(6), bareMark(7, 2n ** 64n - 1n)] }, { timeStep: 2 ** 53 - 1, index: 0, records: [rec(2 ** 53 - 1, 'x'.repeat(200))] }] }),
    // On a whole's link each run says its entry, the first whole and each later one as the step from it.
    delta({ whole: true, runs: [{ timeStep: 0, index: 300, records: [rec(5)] }, { timeStep: 0, index: 301, records: [rec(6)] }, { timeStep: 4, index: 2 ** 53 - 1, records: [rec(7)] }] }),
  ]) assert.deepEqual(again(putDelta, readDelta, d), d)
  // The word: no slot and no run.
  for (const whole of [false, true]) {
    const word = delta({ touched: [], runs: [], whole })
    assert.deepEqual(again(putDelta, readDelta, word), word)
  }
  const cases: [DeltaOut, Why, string][] = [
    [delta({ whole: true, runs: [{ timeStep: 0, index: 0, records: [rec(5)] }] }), 'BadCount', 'a run at index 0'],
    [delta({ whole: true, runs: [{ timeStep: 0, index: 9, records: [rec(5)] }, { timeStep: 0, index: 9, records: [rec(6)] }] }), 'BadCount', 'two runs at one entry'],
    [delta({ whole: true, runs: [{ timeStep: 0, index: 2 ** 53, records: [rec(5)] }] }), 'UnsafeNumber', 'an index past 2^53'],
    [delta({ runs: [] }), 'BadCount', 'a DELTA of no run'],
    [delta({ touched: [] }), 'BadCursor', 'no slot touched'],
    [delta({ runs: [{ timeStep: 0, records: [] }] }), 'BadCount', 'a run of no record'],
    [delta({ runs: [{ timeStep: 0, records: [rec(1)] }, { timeStep: 0, records: [] }] }), 'BadCount', 'a later run of no record'],
    [delta({ runs: [{ timeStep: -1, records: [rec(1)] }] }), 'Unencodable', 'a time step below 0'],
    [delta({ runs: [{ timeStep: 2 ** 53, records: [rec(1)] }] }), 'UnsafeNumber', 'a time step past 2^53'],
    [delta({ runs: [{ timeStep: 0, records: [rec(2 ** 53)] }] }), 'UnsafeNumber', 'a slot sequence past 2^53'],
    [delta({ runs: [{ timeStep: 0, records: [rec(1, 'a\ud800')] }] }), 'NotUtf8', 'a lone surrogate in a record'],
    [delta({ sub: 2 ** 53, runs: [] }), 'BadCount', 'wire\'s name before UnsafeNumber'],
    // A record's number past 2^53 is refused at the message's end, as the read refuses it, so
    // the record's own later fault, a later run's and a later record's are named first.
    [delta({ runs: [{ timeStep: 0, records: [{ ...rec(2 ** 53), body: { ...rec(1).body, change: { type: 'update', rows: ['\ud800'], path: [], at: null, value: 1 } } as LogRecord['body'] }] }] }), 'NotUtf8', 'a slot sequence past 2^53 in a record whose key is not UTF-8'],
    [delta({ runs: [{ timeStep: 0, records: [rec(2 ** 53)] }, { timeStep: 0, records: [] }] }), 'BadCount', 'a slot sequence past 2^53, then a run of no record'],
    [delta({ runs: [{ timeStep: 0, records: [rec(2 ** 53), rec(1, 'a\ud800')] }] }), 'NotUtf8', 'a slot sequence past 2^53, then a lone surrogate'],
    [delta({ runs: [{ timeStep: 0, records: [{ ...rec(1), body: { kind: 'change', numbers: { stream: 9n, number: 2 ** 53, floor: 2 ** 53 }, change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1 } } }] }, { timeStep: 0, records: [] }] }), 'BadCount', 'a number and floor past 2^53, then a run of no record'],
    [delta({ runs: [{ timeStep: 0, records: [{ ...rec(1), body: { kind: 'change', numbers: { stream: 9n, number: 2 ** 53, floor: 2 }, change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1 } } }] }] }), 'UnsafeNumber', 'a number past 2^53'],
    [delta({ runs: [{ timeStep: 2 ** 53, records: [rec(1)] }, { timeStep: 0, records: [] }] }), 'BadCount', 'a time step past 2^53, then a run of no record'],
    [delta({ sub: 2 ** 53, runs: [{ timeStep: 0, records: [rec(1, 'a\ud800')] }] }), 'NotUtf8', 'a sub number past 2^53, then a lone surrogate'],
  ]
  for (const [d, why, what] of cases) putRefuses(putDelta, d, why, what)
})

test('DELTA: the read refuses by wire\'s names, and a number past 2^53 only at its end', () => {
  const recBytes = hex(write((w) => putRecord(w, rec(5))))
  // Sub 1, slot 3 at (0, 7), then the runs.
  const delta = (runs: string): Uint8Array => bytes('01' + '01' + '0300' + '0007' + runs)
  assert.equal(readDelta(0, delta('01' + '00' + '01' + recBytes)).runs[0]?.records.length, 1)
  refuses(() => readDelta(0, delta('00')), 'BadCount')
  refuses(() => readDelta(0, delta('01' + '00' + '00')), 'BadCount')
  refuses(() => readDelta(0, delta('02' + '00' + '01' + recBytes + '00' + '00')), 'BadCount')
  refuses(() => readDelta(0, bytes('01' + '00' + '01' + '00' + '00')), 'BadCursor')
  refuses(() => readDelta(0, delta('01' + '00' + '02' + recBytes)), 'PastEnd')
  refuses(() => readDelta(0, delta('01' + '00' + '01' + recBytes + '00')), 'Trailing')
  // On a whole's link, a run's index follows its count: 300, then a step of 1; a step of 0 is refused.
  assert.deepEqual(readDelta(1, delta('02' + '00' + '01' + 'ac02' + recBytes + '00' + '01' + '01' + recBytes)).runs.map((r) => r.index), [300, 301])
  refuses(() => readDelta(1, delta('02' + '00' + '01' + 'ac02' + recBytes + '00' + '01' + '00' + recBytes)), 'BadCount')
  refuses(() => readDelta(1, delta('01' + '00' + '01' + '00' + recBytes)), 'BadCount')
  refuses(() => readDelta(2, delta('01' + '00' + '01' + recBytes)), 'BadFlags')
  // A run's time step of 2^53, and a record's slot sequence of 2^53: wire reads both; the client
  // refuses them, but only once every record and the trailing bytes are checked.
  const wideStep = (tail: string): Uint8Array => write((w) => { w.raw(delta('01')); w.varintBig(2n ** 53n); w.raw(bytes('01' + recBytes + tail)) })
  refuses(() => readDelta(0, wideStep('')), 'UnsafeNumber')
  refuses(() => readDelta(0, wideStep('00')), 'Trailing')
  const wideSeq = write((w) => {
    const inner = write((v) => { v.u8(0); v.varintBig(2n ** 53n); v.u64(9n); v.varint(1); v.varint(1); v.raw(bytes('0101027531' + '00' + '01')) })
    w.raw(delta('02' + '00' + '01'))
    w.varint(inner.length)
    w.raw(inner)
    w.raw(bytes('00' + '01' + '03' + '1c' + '0000'))
  })
  // The second run's record is a kind 7, must-understand: wire's name wins over the first's 2^53.
  refuses(() => readDelta(0, wideSeq), 'MustUnderstand')
  // A sub number and a record's slot sequence of 2^53, each alone: UnsafeNumber, but only once a
  // byte after the runs is named Trailing. A record's number or floor, which a client of another
  // make may write, reads.
  const W53 = '8080808080808010'
  const one = (f: { sub?: string, seq?: string, number?: string, floor?: string }, tail = ''): Uint8Array => {
    const inner = bytes('00' + (f.seq ?? '05') + '0900000000000000' + (f.number ?? '03') + (f.floor ?? '02') + '0101027531' + '00' + '01')
    return bytes((f.sub ?? '01') + '01' + '0300' + '0007' + '01' + '00' + '01' + hex(Uint8Array.of(inner.length)) + hex(inner) + tail)
  }
  assert.equal(readDelta(0, one({})).runs[0]?.records[0]?.seq, 5)
  for (const f of [{ number: W53 }, { floor: W53 }]) assert.equal(readDelta(0, one(f)).runs[0]?.records[0]?.seq, 5)
  for (const f of [{ sub: W53 }, { seq: W53 }]) {
    refuses(() => readDelta(0, one(f)), 'UnsafeNumber', JSON.stringify(f))
    refuses(() => readDelta(0, one(f, '00')), 'Trailing', JSON.stringify(f))
  }
})

test('C-codec: a DELTA\'s must-understand record stops the read, and with subscribe.42 switched off is stepped over', () => {
  // One run: a record of kind 7, which no slice draws yet, then a plain change.
  const kind7 = '04' + '1c' + '05' + 'aabb'
  const body = bytes('01' + '01' + '0300' + '0007' + '01' + '00' + '02' + kind7 + hex(write((w) => putRecord(w, rec(5)))))
  refuses(() => readDelta(0, body), 'MustUnderstand')
  try {
    switchOff('subscribe.42')
    const d = readDelta(0, body)
    assert.deepEqual(d.runs[0]?.records.map((r) => r.body.kind), ['skipped', 'change'])
    assert.deepEqual(d.runs[0]?.records[0]?.body, { kind: 'skipped', code: 7, bits: 0 })
    assert.ok(offHits() > 0, 'the marker was not reached')
  } finally { switchAllOn() }
  // Change type 3 in a record of a kind a reader may skip still stops it (SHAPES 11.11 rule 3).
  refuses(() => readDelta(0, bytes('01' + '01' + '0300' + '0007' + '01' + '00' + '01' + '02' + '17' + '05')), 'MustUnderstand')
})

test('the flow writers refuse a text that is not a string, and a list that is not a list, as Unencodable', () => {
  putRefuses(putEnd, { sub: 1, code: 141, where: 5 as unknown as string, earliest: null }, 'Unencodable', 'a where that is a number')
  const delta: DeltaOut = { sub: 1, touched: [at(3, 0, 7)], runs: [{ timeStep: 0, records: [rec(5)] }] }
  putRefuses(putDelta, { ...delta, runs: {} as unknown as DeltaOut['runs'] }, 'Unencodable', 'runs that are not a list')
  putRefuses(putDelta, { ...delta, runs: [{ timeStep: 0, records: 'r' as unknown as LogRecord[] }] }, 'Unencodable', 'records that are not a list')
  putRefuses(putDelta, { ...delta, touched: 3 as unknown as SlotAt[] }, 'Unencodable', 'slots that are not a list')
  putRefuses(putSub, { sub: 1, resource: R, selector: ONE_READ, mode: STATE, group: 0, cursor: [], key: 'u1' as unknown as string[] }, 'Unencodable', 'a key that is a string')
  putRefuses(putSnap, { sub: 1, first: true, last: true, place: [at(3, 0, 7)], rows: [{ key: 'u1' as unknown as string[], version: { epoch: 0, seq: 1 }, value: 1 }] }, 'Unencodable', 'a row key that is a string')
})

test('END: each code round trips with its fields, and only with them', () => {
  const end = (over: Partial<End>): End => ({ sub: 1, code: 143, where: null, earliest: null, ...over })
  for (const e of [
    end({}), end({ code: 72, sub: 4 }), end({ code: 142 }), end({ code: 105 }), end({ code: 106 }), end({ code: 107 }),
    end({ code: 141, where: '10.0.0.3:7000' }), end({ code: 141, where: '' }),
    end({ code: 104, earliest: [at(3, 0, 2), at(9, 2, 0)] }), end({ code: 104, at: entry(1, 40) }),
  ]) assert.deepEqual(again(putEnd, readEnd, e), e)
  const cases: [End, Why, string][] = [
    [end({ code: 50 }), 'BadCode', 'code 50'],
    [end({ code: 0 }), 'BadCode', 'code 0'],
    [end({ code: 300 }), 'Unencodable', 'code 300'],
    [end({ where: 'x' }), 'Unencodable', 'a where with end'],
    [end({ code: 141 }), 'Unencodable', 'moved with no where'],
    [end({ code: 104 }), 'Unencodable', 'expired with no earliest place'],
    [end({ earliest: [at(1, 0, 1)] }), 'Unencodable', 'an earliest place with end'],
    [end({ code: 104, earliest: [] }), 'BadCursor', 'an empty earliest place'],
    [end({ at: entry(0, 40) }), 'Unencodable', 'an earliest entry with end'],
    [end({ code: 104, earliest: [at(3, 0, 2)], at: entry(0, 40) }), 'Unencodable', 'two earliest places'],
    [end({ sub: 2 ** 53 }), 'UnsafeNumber', 'a sub number past 2^53'],
    [end({ sub: 2 ** 53, code: 50 }), 'BadCode', 'code 50, with a sub number past 2^53'],
    [end({ sub: 2 ** 53, code: 104, earliest: [] }), 'BadCursor', 'an empty earliest place, with a sub number past 2^53'],
  ]
  for (const [e, why, what] of cases) putRefuses(putEnd, e, why, what)
  refuses(() => readEnd(0, bytes('01' + '32')), 'BadCode')
  refuses(() => readEnd(0, bytes('01' + '68' + '00')), 'BadCursor')
  refuses(() => readEnd(0, bytes('01' + '8f' + '00')), 'Trailing')
  refuses(() => readEnd(1, bytes('01' + '8f' + '0028')), 'BadFlags')
  refuses(() => readEnd(2, bytes('01' + '8f')), 'BadFlags')
  refuses(() => readEnd(0, bytes('01' + '8d')), 'PastEnd')
  refuses(() => readEnd(0, write((w) => { w.varintBig(2n ** 53n); w.u8(143) })), 'UnsafeNumber')
  refuses(() => readEnd(0, write((w) => { w.varintBig(2n ** 53n); w.u8(143); w.u8(0) })), 'Trailing')
})
