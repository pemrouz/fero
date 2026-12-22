// One item of an ask (SHAPES 7.5 fields 14, 15), beyond the golden files: every guard, a
// marked write, a bare mark, and the mark's agreement with the ask's stream.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer } from '../src/codec/num.ts'
import { type Change } from '../src/codec/change.ts'
import { type Guard, type AskItem, type Op, putAskWrite, readAskWrite, putAskMark, readAskItem, checkMark, readStage } from '../src/codec/ask.ts'
import { hex, bytes, refuses, readRefuses, write } from './bytes.ts'

test('asks: every guard round trips, marked or not', () => {
  const guards: Guard[] = [
    { kind: 'none' }, { kind: 'version', version: { epoch: 1, seq: 300 } }, { kind: 'equals', value: { a: [1, null] } },
    { kind: 'absent' }, { kind: 'present' }, { kind: 'lock', name: 'l', token: { epoch: 0, seq: 7 } }, { kind: 'expired' },
  ]
  const change: Change = { type: 'insert', rows: ['l'], path: [], at: 2, value: 7 }
  for (const guard of guards) {
    const b = write((w) => putAskWrite(w, { change, guard }))
    const r = new Reader(b)
    assert.deepEqual(readAskWrite(r), { change, guard, marked: false })
    assert.ok(r.done())
    const marked = write((w) => putAskWrite(w, { change, guard, marked: true }))
    assert.equal(hex(marked), hex(Uint8Array.of((b[0] as number) | 0x40, ...b.subarray(1))))
    assert.deepEqual(readAskWrite(new Reader(marked)), { change, guard, marked: true })
    assert.deepEqual(readAskItem(new Reader(marked)), { kind: 'write', write: { change, guard, marked: true } })
  }
  const w = new Writer()
  refuses(() => putAskWrite(w, { change, guard: { kind: 'version', version: { epoch: 0, seq: 2 ** 47 } } }), 'SeqTooBig')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'other' } as unknown as Guard }), 'BadGuard')
  assert.equal(w.n, 0)
})

test('asks: a marked write has no mark field: the guard is the last field, as in a plain write', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const b = write((w) => putAskWrite(w, { change, guard: { kind: 'none' }, marked: true }))
  b[b.length - 1] = 7
  readRefuses(b, readAskWrite, 'BadGuard')
  readRefuses(b.subarray(0, 3), readAskWrite, 'PastEnd')
  refuses(() => putAskWrite(new Writer(), { change, guard: { kind: 'none' }, marked: 1 as unknown as boolean }), 'Unencodable')
})

test('asks: a bare mark is its kind byte and its slot, read only as an item', () => {
  for (const slot of [0, 9, 4095]) {
    const b = write((w) => putAskMark(w, slot))
    assert.equal(hex(b), '48' + hex(Uint8Array.of(slot & 0xff, slot >> 8)))
    const r = new Reader(b)
    assert.deepEqual(readAskItem(r), { kind: 'mark', slot })
    assert.ok(r.done())
    readRefuses(b, readAskWrite, 'BadKind')
  }
  const w = new Writer()
  w.u8(1)
  refuses(() => putAskMark(w, 4096), 'BadSlot')
  refuses(() => putAskMark(w, -1), 'Unencodable')
  refuses(() => putAskMark(w, 1.5), 'Unencodable')
  assert.equal(w.n, 1)
  // Every other bit beside record kind 2 is refused, change type 3 as must-understand first.
  for (const kind of [0x08, 0x49, 0x4a, 0x68, 0xc8]) readRefuses(bytes(hex(Uint8Array.of(kind)) + '0900'), readAskItem, 'BadKind')
  readRefuses(bytes('4b0900'), readAskItem, 'MustUnderstand')
  readRefuses(bytes('480010'), readAskItem, 'BadSlot')
  readRefuses(bytes('4809'), readAskItem, 'PastEnd')
})

test('asks: an item\'s bit 6 must agree with the ask\'s stream', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const deriver = (1n << 63n) | 7n
  const plainWrite: AskItem = { kind: 'write', write: { change, guard: { kind: 'none' }, marked: false } }
  const markedWrite: AskItem = { kind: 'write', write: { change, guard: { kind: 'none' }, marked: true } }
  const bare: AskItem = { kind: 'mark', slot: 9 }
  checkMark(9n, plainWrite)
  checkMark(9n, { kind: 'write', write: { change, guard: { kind: 'none' } } })
  checkMark(deriver, markedWrite)
  checkMark(deriver, bare)
  refuses(() => checkMark(deriver, plainWrite), 'BadMark')
  refuses(() => checkMark(9n, markedWrite), 'BadMark')
  refuses(() => checkMark(9n, bare), 'BadMark')
})

test('asks: a change of an unknown type writes nothing', () => {
  const w = new Writer()
  w.u8(1)
  for (const type of ['move', 'Update', undefined]) {
    refuses(() => putAskWrite(w, { change: { type, rows: ['a'], path: [], at: null, value: 5 } as unknown as Change, guard: { kind: 'none' } }), 'Unencodable')
    assert.equal(w.n, 1)
  }
})

test('asks: change type 3 is refused before any other fault in a write\'s kind byte', () => {
  // The write after the kind byte: row key "u1", a field path of 0 steps, the value null, no
  // guard; 0x83 carries an empty more-flags byte first. SHAPES 11.11 rule 3: a code a reader
  // must understand wins over the record kind and bit 7, as wire's ask_write reads it.
  const body = '010102753100' + '01' + '00'
  for (const kind of [0x03, 0x07, 0x0b, 0x0f, 0x43, 0x47, 0x83, 0xc7]) {
    const b = bytes(hex(Uint8Array.of(kind)) + (kind & 0x80 ? '01' : '') + body)
    readRefuses(b, readAskWrite, 'MustUnderstand')
    readRefuses(b, readAskItem, 'MustUnderstand')
  }
  // The same bytes without type 3 keep their own faults.
  for (const kind of [0x04, 0x0c, 0x44, 0x80, 0xc4]) {
    const b = bytes(hex(Uint8Array.of(kind)) + (kind & 0x80 ? '01' : '') + body)
    readRefuses(b, readAskWrite, 'BadKind')
    readRefuses(b, readAskItem, 'BadKind')
  }
})

test('a stage is read as wire reads it, and a refused stage leaves the reader where it was', () => {
  const r = new Reader(bytes('00ee'))
  assert.equal(readStage(r), 0)
  assert.equal(r.at, 1)
  readRefuses(bytes('01'), readStage, 'NotZero')
  readRefuses(bytes('02ee'), readStage, 'NotZero')
  readRefuses(bytes('03'), readStage, 'BadCode')
  readRefuses(bytes('ff'), readStage, 'BadCode')
  readRefuses(bytes(''), readStage, 'PastEnd')
})

test('asks: an op (field 16, since A2) round trips: bit 7 and more flags bit 5, then the op after the guard', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: ['stock'], at: null, value: -1 }
  const ops: Op[] = [
    { kind: 'add' }, { kind: 'max' }, { kind: 'min' },
    { kind: 'bounded', min: { value: 0 }, max: null }, { kind: 'bounded', min: null, max: { value: 1.5 } },
    { kind: 'bounded', min: { value: -2 }, max: { value: 'z' } }, { kind: 'merge' },
  ]
  const plain = write((w) => putAskWrite(w, { change, guard: { kind: 'present' } }))
  for (const op of ops) {
    for (const marked of [false, true]) {
      const b = write((w) => putAskWrite(w, { change, guard: { kind: 'present' }, marked, op }))
      assert.equal(b[0], (plain[0] as number) | 0x80 | (marked ? 0x40 : 0), 'bit 7 set')
      assert.equal(b[1], 0x20, 'more flags: bit 5 alone')
      assert.equal(hex(b.subarray(2, plain.length + 1)), hex(plain.subarray(1)), 'the change and the guard as a plain write has them')
      const r = new Reader(b)
      assert.deepEqual(readAskWrite(r), { change, guard: { kind: 'present' }, marked, op })
      assert.ok(r.done())
    }
  }
  // The guard none, then kind 4, bounds byte bit 0, and the min, int 0: as wire's golden file has it.
  assert.equal(hex(write((w) => putAskWrite(w, { change, guard: { kind: 'none' }, op: { kind: 'bounded', min: { value: 0 }, max: null } }))).slice(-10), '0004010500')
})

test('asks: an op\'s refusals: on a change that is not an update with no at (BadOp), a kind or bounds byte out of form (BadOp), more flags but bit 5 (BadKind)', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const w = new Writer()
  refuses(() => putAskWrite(w, { change: { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'a remove')
  refuses(() => putAskWrite(w, { change: { ...change, type: 'insert', at: 0 }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'an insert')
  refuses(() => putAskWrite(w, { change: { ...change, at: 1 }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'an update with at')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'none' }, op: { kind: 'bounded', min: null, max: null } }), 'BadOp', 'no bound')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'none' }, op: { kind: 'push' } as unknown as Op }), 'BadOp', 'a kind no step draws')
  assert.equal(w.n, 0, 'a refusal leaves the writer as it was')
  const good = write((w2) => putAskWrite(w2, { change, guard: { kind: 'none' }, op: { kind: 'bounded', min: { value: 0 }, max: null } }))
  const at = (i: number, v: number): Uint8Array => { const b = good.slice(); b[i] = v; return b }
  const kindAt = good.length - 4
  // Kind 5, merge, reads since the merges' step (spec/SURFACE.md 5.9).
  for (const k of [0, 6, 255]) readRefuses(at(kindAt, k), readAskWrite, 'BadOp')
  for (const which of [0, 4, 7]) readRefuses(at(kindAt + 1, which), readAskWrite, 'BadOp')
  for (const more of [0x00, 0x01, 0x40, 0x60, 0xa0]) readRefuses(at(1, more), readAskWrite, 'BadKind')
  readRefuses(good.subarray(0, good.length - 1), readAskWrite, 'PastEnd')
  // Bit 7 on a remove: its more flags read, then the op refused on its change.
  const rm = write((w2) => putAskWrite(w2, { change: { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }, guard: { kind: 'none' } }))
  readRefuses(Uint8Array.of((rm[0] as number) | 0x80, 0x20, ...rm.subarray(1), 1), readAskWrite, 'BadOp')
})
