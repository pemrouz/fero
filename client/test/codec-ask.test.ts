// One item of an ask (SHAPES 7.5 fields 14, 15), beyond the golden files: every guard, a
// marked write, a bare mark, and the mark's agreement with the ask's stream.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer, type Why } from '../src/codec/num.ts'
import { type Change } from '../src/codec/change.ts'
import { type Guard, type AskItem, type AskWrite, type Op, type Ask, putAskWrite, readAskWrite, putAskMark, readAskItem, checkMark, readStage, encodeAskItem, encodeAskItems, beginAsk, putAsk, readAsk, TTL_MOST } from '../src/codec/ask.ts'
import { readMessage } from '../src/codec/frame.ts'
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
  // guard; 0x83 carries a more-flags byte of bit 3 first, which no write has (bit 0 is a
  // ttl's, bit 1 a tie's). SHAPES 11.11 rule 3: a code a reader must understand wins over the
  // record kind and bit 7, as wire's ask_write reads it.
  const body = '010102753100' + '01' + '00'
  for (const kind of [0x03, 0x07, 0x0b, 0x0f, 0x43, 0x47, 0x83, 0xc7]) {
    const b = bytes(hex(Uint8Array.of(kind)) + (kind & 0x80 ? '08' : '') + body)
    readRefuses(b, readAskWrite, 'MustUnderstand')
    readRefuses(b, readAskItem, 'MustUnderstand')
  }
  // The same bytes without type 3 keep their own faults.
  for (const kind of [0x04, 0x0c, 0x44, 0x80, 0xc4]) {
    const b = bytes(hex(Uint8Array.of(kind)) + (kind & 0x80 ? '08' : '') + body)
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

test('asks: an op (field 16) round trips: bit 7 and more flags bit 5, then the op after the guard', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: ['stock'], at: null, value: -1 }
  const ops: Op[] = [
    { kind: 'add' }, { kind: 'max' }, { kind: 'min' },
    { kind: 'bounded', min: { value: 0 }, max: null }, { kind: 'bounded', min: null, max: { value: 1.5 } },
    { kind: 'bounded', min: { value: -2 }, max: { value: 'z' } }, { kind: 'merge' }, { kind: 'now' }, { kind: 'push' },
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

test('asks: an op\'s refusals: on a change that is not an update with no at (BadOp), a kind or bounds byte out of form (BadOp), more flags but bit 5 or 6 (BadKind)', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const w = new Writer()
  refuses(() => putAskWrite(w, { change: { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'a remove')
  refuses(() => putAskWrite(w, { change: { ...change, type: 'insert', at: 0 }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'an insert')
  refuses(() => putAskWrite(w, { change: { ...change, at: 1 }, guard: { kind: 'none' }, op: { kind: 'add' } }), 'BadOp', 'an update with at')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'none' }, op: { kind: 'bounded', min: null, max: null } }), 'BadOp', 'no bound')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'none' }, op: { kind: 'sort' } as unknown as Op }), 'BadOp', 'a kind no step draws')
  assert.equal(w.n, 0, 'a refusal leaves the writer as it was')
  const good = write((w2) => putAskWrite(w2, { change, guard: { kind: 'none' }, op: { kind: 'bounded', min: { value: 0 }, max: null } }))
  const at = (i: number, v: number): Uint8Array => { const b = good.slice(); b[i] = v; return b }
  const kindAt = good.length - 4
  // Kind 5, merge, reads (spec/SURFACE.md 5.9); kind 6, touch, is refused here, on a value that
  // is not undefined.
  for (const k of [0, 6, 9, 255]) readRefuses(at(kindAt, k), readAskWrite, 'BadOp')
  for (const which of [0, 4, 7]) readRefuses(at(kindAt + 1, which), readAskWrite, 'BadOp')
  // Bit 0 is a ttl's (spec/SURFACE.md 5.13) and bit 1 a tie's (5.17): the other bits stay refused.
  for (const more of [0x00, 0x04, 0x08, 0x41, 0x42, 0x60, 0x61, 0x62, 0xa0]) readRefuses(at(1, more), readAskWrite, 'BadKind')
  // Bit 6 alone is a room write's (spec/SURFACE.md 5.9), and this one's value is no object.
  readRefuses(at(1, 0x40), readAskWrite, 'BadRoom')
  readRefuses(good.subarray(0, good.length - 1), readAskWrite, 'PastEnd')
  // Bit 7 on a remove: its more flags read, then the op refused on its change.
  const rm = write((w2) => putAskWrite(w2, { change: { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }, guard: { kind: 'none' } }))
  readRefuses(Uint8Array.of((rm[0] as number) | 0x80, 0x20, ...rm.subarray(1), 1), readAskWrite, 'BadOp')
})

test('asks: a room write (spec/SURFACE.md 5.9) round trips: bit 7 and more flags bit 6, its row key the room\'s one step, no guard', () => {
  const set: Change = { type: 'update', rows: ['g1'], path: [], at: null, value: { u1: 1, u2: 'x' } }
  const rm: Change = { type: 'remove', rows: ['g1'], path: [], at: null, value: undefined }
  for (const change of [set, rm, { ...set, value: {} }]) {
    const b = write((w) => putAskWrite(w, { change, guard: { kind: 'none' }, room: true }))
    assert.equal((b[0] as number) & 0x80, 0x80)
    assert.equal(b[1], 0x40)
    const back = readAskWrite(new Reader(b))
    assert.deepEqual(back, { change, guard: { kind: 'none' }, marked: false, room: true })
    assert.deepEqual(write((w) => putAskWrite(w, back)), b)
  }
  // As wire's golden file has it.
  assert.equal(hex(write((w) => putAskWrite(w, { change: set, guard: { kind: 'none' }, room: true }))), '80400101026731000802027531050202753207017800')
  // A plain write is no room's: a read gives no `room` key.
  assert.equal('room' in readAskWrite(new Reader(write((w) => putAskWrite(w, { change: set, guard: { kind: 'none' } })))), false)
})

test('asks: a room write out of its form is refused, written or read: BadRoom, a mark BadMark, an op beside it BadKind, in a batch BadRoom', () => {
  const set: Change = { type: 'update', rows: ['g1'], path: [], at: null, value: { u1: 1 } }
  const none: Guard = { kind: 'none' }
  const w = new Writer()
  const bad: [Change, Guard, Why][] = [
    [{ ...set, rows: ['g1', 'u1'] }, none, 'BadRoom'],
    [{ ...set, rows: [] }, none, 'EmptyKey'],
    [{ ...set, path: ['a'] }, none, 'BadRoom'],
    [{ ...set, at: 0 }, none, 'BadRoom'],
    [{ ...set, type: 'insert' }, none, 'BadRoom'],
    [{ ...set, value: [1] }, none, 'BadRoom'],
    [{ ...set, value: 1 }, none, 'BadRoom'],
    [{ ...set, value: null }, none, 'BadRoom'],
    [set, { kind: 'absent' }, 'BadRoom'],
    [{ type: 'remove', rows: ['g1'], path: [], at: null, value: undefined }, { kind: 'present' }, 'BadRoom'],
  ]
  for (const [change, guard, why] of bad) {
    refuses(() => putAskWrite(w, { change, guard, room: true }), why, JSON.stringify(change))
  }
  refuses(() => putAskWrite(w, { change: set, guard: none, room: true, marked: true }), 'BadMark')
  refuses(() => putAskWrite(w, { change: set, guard: none, room: true, op: { kind: 'merge' } }), 'BadKind')
  assert.equal(w.n, 0, 'a refusal leaves the writer as it was')
  // Read: each of the same faults, made by hand on the good bytes.
  const good = write((w2) => putAskWrite(w2, { change: set, guard: none, room: true }))
  const plain = (c: Change, g: Guard = none): Uint8Array => {
    const b = write((w2) => putAskWrite(w2, { change: c, guard: g }))
    return Uint8Array.of((b[0] as number) | 0x80, 0x40, ...b.subarray(1))
  }
  readRefuses(plain({ ...set, rows: ['g1', 'u1'] }), readAskWrite, 'BadRoom')
  readRefuses(plain({ ...set, path: ['a'] }), readAskWrite, 'BadRoom')
  readRefuses(plain({ ...set, at: 0 }), readAskWrite, 'BadRoom')
  readRefuses(plain({ ...set, type: 'insert', at: null }), readAskWrite, 'BadRoom')
  readRefuses(plain({ ...set, value: [1] }), readAskWrite, 'BadRoom')
  readRefuses(plain(set, { kind: 'absent' }), readAskWrite, 'BadRoom')
  readRefuses(Uint8Array.of((good[0] as number) | 0x40, ...good.subarray(1)), readAskWrite, 'BadMark')
  readRefuses(Uint8Array.of(good[0] as number, 0x60, ...good.subarray(2), 5), readAskWrite, 'BadKind')
})

test('asks: a ttl (field 20) and a touch (op kind 6) round trip: the ttl after the guard, before an op', () => {
  // spec/SURFACE.md 5.13 picks 7 and 8; wire's tests/ttl.rs T1.
  const set: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: { a: 1 } }
  const field: Change = { type: 'update', rows: ['u1'], path: ['stock'], at: null, value: 2 }
  const touch: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: undefined }
  const cases: [AskWrite, number][] = [
    [{ change: set, guard: { kind: 'none' }, ttl: 1 }, 0x01],
    [{ change: set, guard: { kind: 'expired' }, ttl: 60_000 }, 0x01],
    [{ change: set, guard: { kind: 'none' }, ttl: TTL_MOST }, 0x01],
    // A field write may carry one: the leader refuses it `field-ttl`.
    [{ change: field, guard: { kind: 'present' }, ttl: 300 }, 0x01],
    [{ change: field, guard: { kind: 'none' }, ttl: 300, op: { kind: 'add' } }, 0x21],
    [{ change: touch, guard: { kind: 'none' }, ttl: 5_000, op: { kind: 'touch' } }, 0x21],
    [{ change: touch, guard: { kind: 'present' }, op: { kind: 'touch' } }, 0x20],
  ]
  for (const [a, more] of cases) {
    for (const marked of [false, true]) {
      const x = { ...a, marked }
      const b = write((w) => putAskWrite(w, x))
      assert.equal((b[0] as number) & 0x80, 0x80, 'bit 7 set')
      assert.equal(b[1], more, 'the more-flags byte')
      const r = new Reader(b)
      assert.deepEqual(readAskWrite(r), x)
      assert.ok(r.done())
      if (x.ttl !== undefined) {
        // The ttl's varint sits after the guard and before the op.
        const bare = write((w) => putAskWrite(w, { ...x, ttl: undefined }))
        const ttl = write((w) => w.varint(x.ttl as number))
        const opLen = x.op === undefined ? 0 : 1
        const head = x.op === undefined ? 1 : 2
        assert.equal(hex(b.subarray(b.length - opLen - ttl.length, b.length - opLen)), hex(ttl))
        assert.equal(hex(b.subarray(2, b.length - opLen - ttl.length)), hex(bare.subarray(head, bare.length - opLen)))
      }
    }
  }
  // A batch's row items each carry their own ttl.
  const items = encodeAskItems([{ change: set, guard: { kind: 'none' }, ttl: 10 }, { change: { ...set, rows: ['u1'] }, guard: { kind: 'none' }, ttl: 20 }])
  const r = new Reader(items.bytes)
  assert.equal(readAskWrite(r).ttl, 10)
  assert.equal(readAskWrite(r).ttl, 20)
})

test('asks: a ttl\'s and a touch\'s refusals by wire\'s names, at the writer and the read', () => {
  const set: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const touch: Change = { ...set, value: undefined }
  const w = new Writer()
  for (const ttl of [0, -1, 1.5, TTL_MOST + 1, Infinity, NaN, '5' as unknown as number]) {
    refuses(() => putAskWrite(w, { change: set, guard: { kind: 'none' }, ttl }), 'BadTtl', String(ttl))
  }
  const remove: Change = { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }
  refuses(() => putAskWrite(w, { change: remove, guard: { kind: 'none' }, ttl: 5 }), 'BadTtl', 'a remove')
  refuses(() => putAskWrite(w, { change: { ...set, type: 'insert', at: 0 }, guard: { kind: 'none' }, ttl: 5 }), 'BadTtl', 'an insert')
  refuses(() => putAskWrite(w, { change: { ...set, at: 1 }, guard: { kind: 'none' }, ttl: 5, op: { kind: 'add' } }), 'BadTtl', 'with at and an op')
  refuses(() => putAskWrite(w, { change: { ...touch, path: ['a'] }, guard: { kind: 'none' }, op: { kind: 'touch' } }), 'BadOp', 'a touch on a field')
  refuses(() => putAskWrite(w, { change: set, guard: { kind: 'none' }, op: { kind: 'touch' } }), 'BadOp', 'a touch with a value')
  refuses(() => putAskWrite(w, { change: set, guard: { kind: 'none' }, ttl: 5, room: true }), 'BadKind', 'a room write with a ttl')
  refuses(() => encodeAskItems([{ change: touch, guard: { kind: 'none' }, op: { kind: 'touch' } }, { change: set, guard: { kind: 'none' } }]), 'BadOp', 'a touch in a batch')
  assert.equal(w.n, 0, 'a refusal leaves the writer as it was')
  // The read, by wire's names.
  const good = write((w2) => putAskWrite(w2, { change: set, guard: { kind: 'none' }, ttl: 5 }))
  const withTtl = (v: Uint8Array): Uint8Array => Uint8Array.of(...good.subarray(0, good.length - 1), ...v)
  readRefuses(withTtl(Uint8Array.of(0)), readAskWrite, 'BadTtl')
  readRefuses(withTtl(write((w2) => w2.varintBig(2n ** 53n))), readAskWrite, 'BadTtl')
  readRefuses(good.subarray(0, good.length - 1), readAskWrite, 'PastEnd')
  const rm = write((w2) => putAskWrite(w2, { change: remove, guard: { kind: 'none' } }))
  readRefuses(Uint8Array.of((rm[0] as number) | 0x80, 0x01, ...rm.subarray(1), 5), readAskWrite, 'BadTtl')
  readRefuses(Uint8Array.of((rm[0] as number) | 0x80, 0x21, ...rm.subarray(1), 5, 1), readAskWrite, 'BadTtl')
  const t = write((w2) => putAskWrite(w2, { change: touch, guard: { kind: 'none' }, op: { kind: 'touch' } }))
  const field = write((w2) => putAskWrite(w2, { change: { ...touch, path: ['a'] }, guard: { kind: 'none' }, op: { kind: 'add' } }))
  field[field.length - 1] = 6
  readRefuses(field, readAskWrite, 'BadOp')
  readRefuses(Uint8Array.of(...t.subarray(0, t.length - 3), 0x01, 0x00, 0x06), readAskWrite, 'BadOp')
})

test('asks: a tie (more-flags bit 1, spec/SURFACE.md 5.17) round trips alone and with a ttl, an op or both', () => {
  // wire's tests/tie.rs I1.
  const set: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: { a: 1 } }
  const field: Change = { ...set, path: ['x'], value: 2 }
  const cases: [AskWrite, number][] = [
    [{ change: set, guard: { kind: 'none' }, tie: true }, 0x02],
    [{ change: set, guard: { kind: 'absent' }, ttl: 1000, tie: true }, 0x03],
    [{ change: set, guard: { kind: 'none' }, op: { kind: 'add' }, tie: true }, 0x22],
    [{ change: set, guard: { kind: 'none' }, ttl: 300, op: { kind: 'max' }, tie: true }, 0x23],
    // A field write may carry one: the leader refuses it `field-ttl`.
    [{ change: field, guard: { kind: 'none' }, tie: true }, 0x02],
  ]
  for (const [a, more] of cases) {
    const x = { ...a, marked: false }
    const b = write((w) => putAskWrite(w, x))
    assert.equal(b[1], more, 'the more-flags byte')
    const r = new Reader(b)
    assert.deepEqual(readAskWrite(r), x)
    assert.ok(r.done())
    // The same write untied differs by the bit alone, or by the byte when the tie is alone.
    const plain = write((w) => putAskWrite(w, { ...x, tie: undefined }))
    if (more === 0x02) assert.equal(hex(Uint8Array.of((plain[0] as number) | 0x80, 0x02, ...plain.subarray(1))), hex(b))
    else assert.equal(hex(Uint8Array.of(plain[0] as number, (plain[1] as number) | 0x02, ...plain.subarray(2))), hex(b))
  }
  // A batch's row items each carry their own, and its body says it holds one.
  const items = encodeAskItems([{ change: set, guard: { kind: 'none' }, tie: true }, { change: set, guard: { kind: 'none' } }])
  assert.equal(items.kind === 'item' && items.tied, true)
  const r = new Reader(items.bytes)
  assert.equal(readAskWrite(r).tie, true)
  assert.equal(readAskWrite(r).tie, undefined)
})

test('asks: a tie\'s refusals by wire\'s names, at the writer and the read, its stream among them', () => {
  // wire's tests/tie.rs I2.
  const set: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const remove: Change = { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined }
  const touch: Change = { ...set, value: undefined }
  const w = new Writer()
  const none: Guard = { kind: 'none' }
  refuses(() => putAskWrite(w, { change: remove, guard: none, tie: true }), 'BadKind', 'a remove')
  refuses(() => putAskWrite(w, { change: { ...set, type: 'insert', at: 0 }, guard: none, tie: true }), 'BadKind', 'an insert')
  refuses(() => putAskWrite(w, { change: { ...set, at: 2 }, guard: none, tie: true }), 'BadKind', 'at')
  refuses(() => putAskWrite(w, { change: remove, guard: none, ttl: 5, tie: true }), 'BadTtl', 'a remove with a ttl')
  refuses(() => putAskWrite(w, { change: remove, guard: none, op: { kind: 'add' }, tie: true }), 'BadOp', 'a remove with an op')
  refuses(() => putAskWrite(w, { change: set, guard: none, marked: true, tie: true }), 'BadKind', 'marked')
  refuses(() => putAskWrite(w, { change: { ...set, rows: ['g1'], value: {} }, guard: none, room: true, tie: true }), 'BadKind', 'a room write')
  refuses(() => putAskWrite(w, { change: touch, guard: none, op: { kind: 'touch' }, ttl: 5, tie: true }), 'BadOp', 'a touch')
  refuses(() => putAskWrite(w, { change: set, guard: none, tie: 1 as unknown as boolean }), 'Unencodable', 'not a boolean')
  assert.equal(w.n, 0, 'a refusal leaves the writer as it was')
  // The read.
  const good = write((w2) => putAskWrite(w2, { change: set, guard: none, tie: true }))
  const rm = write((w2) => putAskWrite(w2, { change: remove, guard: none }))
  readRefuses(Uint8Array.of((rm[0] as number) | 0x80, 0x02, ...rm.subarray(1)), readAskWrite, 'BadKind')
  readRefuses(Uint8Array.of((good[0] as number) | 0x40, ...good.subarray(1)), readAskWrite, 'BadKind')
  for (const more of [0x06, 0x0a, 0x12, 0x42, 0x43, 0x62]) readRefuses(Uint8Array.of(good[0] as number, more, ...good.subarray(2)), readAskWrite, 'BadKind')
  const t = write((w2) => putAskWrite(w2, { change: touch, guard: none, op: { kind: 'touch' } }))
  readRefuses(Uint8Array.of(t[0] as number, 0x22, ...t.subarray(2)), readAskWrite, 'BadOp')
})

test('asks: a tied write in stream 0 or of a stream with bit 63 is BadKind, first or later in a batch, written or read', () => {
  // wire's tests/tie.rs I2: no lease binds those streams; bit 63 is refused so before the mark's check.
  const set: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const tied: AskItem = { kind: 'write', write: { change: set, guard: { kind: 'none' }, tie: true } }
  const plain: AskItem = { kind: 'write', write: { change: set, guard: { kind: 'none' } } }
  const ask = (stream: bigint, item: AskItem, more: AskItem[]): Ask => ({
    ask: 1, kind: 'write', resource: new Uint8Array(16), check: null,
    numbers: (stream & (1n << 63n)) !== 0n ? { mark: true, stream, number: 1n, floor: 0n, before: 0n } : { stream, number: 1, floor: 0, before: 0 },
    copy: 0, callId: 1, timeLeft: 0, stage: 0, rows: [], path: [], item, more, call: null,
  })
  for (const [item, more] of [[tied, []], [tied, [plain]], [plain, [tied]]] as [AskItem, AskItem[]][]) {
    refuses(() => putAsk(new Writer(64), ask(0n, item, more)), 'BadKind', 'stream 0')
    // An untied first write on a stream with bit 63 meets the mark's check first.
    refuses(() => putAsk(new Writer(64), ask((1n << 63n) | 9n, item, more)), item === tied ? 'BadKind' : 'BadMark', 'bit 63')
    // The same bytes, read: a session's stream writes them, and the head is laid over.
    const out = new Writer(64)
    putAsk(out, ask(9n, item, more))
    const m = readMessage(new Reader(out.copy()))
    const back = readAsk(m.flags, m.body)
    assert.equal(back.item?.kind === 'write' && (back.item.write.tie === true) === (item === tied), true)
    const body = m.body.slice()
    body.fill(0, 18, 26)
    refuses(() => readAsk(m.flags, body), 'BadKind', 'stream 0, read')
  }
  // A body encoded once and its fresh head: the head's stream is checked against the tie it holds.
  refuses(() => beginAsk(new Writer(64), ask(0n, tied, []), encodeAskItem(tied)), 'BadKind', 'beginAsk, one write')
  refuses(() => beginAsk(new Writer(64), ask(0n, plain, []), encodeAskItems([plain.write, tied.write])), 'BadKind', 'beginAsk, a batch')
  assert.doesNotThrow(() => beginAsk(new Writer(64), ask(0n, plain, []), encodeAskItem(plain)))
})
