// One write of an ask (SHAPES 7.5 fields 14, 15), beyond the golden files: every guard, and
// a mark not taken yet.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer } from '../src/codec/num.ts'
import { type Change } from '../src/codec/change.ts'
import { type Guard, putAskWrite, readAskWrite } from '../src/codec/ask.ts'
import { refuses, readRefuses, write } from './bytes.ts'

test('asks: every guard round trips, and a mark is not taken yet', () => {
  const guards: Guard[] = [
    { kind: 'none' }, { kind: 'version', version: { epoch: 1, seq: 300 } }, { kind: 'equals', value: { a: [1, null] } },
    { kind: 'absent' }, { kind: 'present' }, { kind: 'lock', name: 'l', token: { epoch: 0, seq: 7 } }, { kind: 'expired' },
  ]
  const change: Change = { type: 'insert', rows: ['l'], path: [], at: 2, value: 7 }
  for (const guard of guards) {
    const b = write((w) => putAskWrite(w, { change, guard }))
    const r = new Reader(b)
    assert.deepEqual(readAskWrite(r), { change, guard })
    assert.ok(r.done())
    const marked = b.slice()
    marked[0] = (marked[0] as number) | 0x40
    readRefuses(marked, readAskWrite, 'MarkNotYet')
  }
  const w = new Writer()
  refuses(() => putAskWrite(w, { change, guard: { kind: 'version', version: { epoch: 0, seq: 2 ** 47 } } }), 'SeqTooBig')
  refuses(() => putAskWrite(w, { change, guard: { kind: 'other' } as unknown as Guard }), 'BadGuard')
  assert.equal(w.n, 0)
})

test('asks: a mark is refused only where its fields would be read, after the guard', () => {
  const change: Change = { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }
  const b = write((w) => putAskWrite(w, { change, guard: { kind: 'none' } }))
  b[0] = (b[0] as number) | 0x40
  b[b.length - 1] = 7
  readRefuses(b, readAskWrite, 'BadGuard')
  readRefuses(b.subarray(0, 3), readAskWrite, 'PastEnd')
})

test('asks: a change of an unknown type writes nothing', () => {
  const w = new Writer()
  w.u8(1)
  for (const type of ['move', 'Update', undefined]) {
    refuses(() => putAskWrite(w, { change: { type, rows: ['a'], path: [], at: null, value: 5 } as unknown as Change, guard: { kind: 'none' } }), 'Unencodable')
    assert.equal(w.n, 1)
  }
})
