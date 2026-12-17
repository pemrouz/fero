// J-turn (server/DESIGN.md 5.3; 2.7 and 2.10, as built at S5): the main thread's turn on a
// scripted line. It takes until a take ends without kind 13 (SHAPES 10.3, since H4c) and hands
// each item on in the order it came; it reads no notice while nothing listens; finish() makes no crossing a step that left
// no writes, and never takes (main-wake.1); a local reader's throw is one fault line and the
// turn goes on (fault.1); a take that does not read, or names what the main thread never made,
// throws.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Main } from '../main.ts'
import { BATCH, ENDED, LEADERSHIP, MORE, NOTICES, OPENED } from '../items.ts'
import { ID, batch, ended, leadership, notices, opened, scripted, settle, subMessage, take } from './stub.ts'
import { RETRY } from '../../client/src/codec/flow.ts'
import { Writer } from '../../client/src/codec/num.ts'

/** A body made by hand. */
const bytes = (fill: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  fill(w)
  return w.copy()
}

const quiet = (lines: string[] = []) => (where: string, e: unknown): void => { lines.push(`${where}: ${e instanceof Error ? e.message : String(e)}`) }

test('a turn takes until a take ends without kind 13, and hands each item on in the order it came', async () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    const got: string[] = []
    m.sub(subMessage(5), { batch: (g, b) => got.push(`batch ${g.group} ${b.length}`), end: (e) => got.push(`end ${e.code}`) })
    const open = m.open('orders')
    let resolved = false
    void open.then(() => { resolved = true })
    line.calls.length = 0
    // Notices whose bytes are not notices at all: nothing listens, so the main thread never reads them.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 4)], [NOTICES, notices(1, [0xff, 0xff, 0xff])], [BATCH, batch(5, 0, 1)]))
    line.takes.push(take([ENDED, ended(5, RETRY)], [OPENED, opened(1)]))
    m.turn()
    // The first take ended with kind 13; the second without it, so no third take.
    assert.deepEqual(line.names(), ['take', 'take'])
    assert.deepEqual(got, ['batch 0 55', `end ${RETRY}`])
    assert.deepEqual(m.leads({ id: ID, group: 0 }), { leads: true, term: 4 })
    assert.equal(m.leads({ id: ID, group: 1 }), undefined)
    assert.equal(m.started(), true)
    await settle()
    assert.equal(resolved, true)
    // A loss is the table's too.
    line.takes.push(take([LEADERSHIP, leadership(0, false, 4)]))
    m.turn()
    assert.deepEqual(m.leads({ id: ID, group: 0 }), { leads: false, term: 4 })
  } finally {
    done()
  }
})

test('a take without kind 13 ends the turn, though more waits; kind 13 alone, with a body, or not last throws (SHAPES 10.3)', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    m.open('orders')
    line.more = false
    line.takes.push(take([OPENED, opened(1)]), take([LEADERSHIP, leadership(0, true, 2)]))
    line.calls.length = 0
    m.turn()
    assert.deepEqual(line.names(), ['take'], 'no take after one that left nothing behind')
    assert.equal(m.leads({ id: ID, group: 0 }), undefined)
    // The next wake takes what waits.
    line.calls.length = 0
    m.turn()
    assert.deepEqual(line.names(), ['take'])
    assert.deepEqual(m.leads({ id: ID, group: 0 }), { leads: true, term: 2 })
    // A kind 13 the test puts in: the turn takes again.
    line.takes.push(take([LEADERSHIP, leadership(0, false, 2)], [MORE, new Uint8Array(0)]))
    line.calls.length = 0
    m.turn()
    assert.deepEqual(line.names(), ['take', 'take'])
    assert.deepEqual(m.leads({ id: ID, group: 0 }), { leads: false, term: 2 })
    // Kind 13 alone would say "more" for ever; with a body, or before another item, it is not Node's.
    for (const bad of [take([MORE, new Uint8Array(0)]), take([LEADERSHIP, leadership(1, true, 2)], [MORE, Uint8Array.of(0)]), take([MORE, new Uint8Array(0)], [LEADERSHIP, leadership(1, true, 2)])]) {
      line.takes.push(bad)
      assert.throws(() => m.turn(), /kind 13: (alone in its take|a body|its body does not read|an item after it)/)
      line.takes.length = 0
    }
  } finally {
    done()
  }
})

test('finish() makes no crossing when the step left no writes, and never takes (main-wake.1)', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    m.open('orders')
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal(m.started(), true)
    line.calls.length = 0
    // Something new waits, but no wake came for it: the main thread must not look.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 2)]))
    m.finish()
    assert.deepEqual(line.names(), [], 'a poll after the hand-in')
    assert.equal(m.started(), false)
  } finally {
    done()
  }
})

test('a local reader\'s throw is one fault line, and the turn goes on (fault.1)', () => {
  const { line, done } = scripted()
  try {
    const lines: string[] = []
    const m = new Main({ founding: { voters: 3 }, print: quiet(lines) })
    let after = 0
    m.sub(subMessage(1), { batch: () => { throw new Error('app bug') }, end: () => {} })
    m.sub(subMessage(2), { batch: () => { after++ }, end: () => {} })
    line.takes.push(take([BATCH, batch(1, 0, 1)], [BATCH, batch(2, 0, 1)]))
    m.turn()
    assert.deepEqual(lines, ['local reader: app bug'])
    assert.equal(after, 1, 'the next item was handed on')
  } finally {
    done()
  }
})

test('a batch or an end handed to a local reader says started(): its reader may wake app code awaiting it', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    m.sub(subMessage(5), { batch: () => {}, end: () => {} })
    m.finish()
    line.takes.push(take([BATCH, batch(5, 0, 1)]))
    m.turn()
    assert.equal(m.started(), true, 'a batch')
    m.finish()
    line.takes.push(take([ENDED, ended(5, RETRY)]))
    m.turn()
    assert.equal(m.started(), true, 'an end')
  } finally {
    done()
  }
})

test('a sub number ends with its reader: an item for it is refused, and a new reader may take it', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    const got: string[] = []
    m.sub(subMessage(5), { batch: () => got.push('old batch'), end: () => got.push('old end') })
    line.takes.push(take([ENDED, ended(5, RETRY)]))
    m.turn()
    // The ended reader is gone: a late batch or end for its number is Node's fault.
    line.takes.push(take([BATCH, batch(5, 0, 1)]))
    assert.throws(() => m.turn(), /a batch for sub 5/)
    line.takes.length = 0
    line.takes.push(take([ENDED, ended(5, RETRY)]))
    assert.throws(() => m.turn(), /an end for sub 5/)
    line.takes.length = 0
    // The number is free again: the next reader takes it, and gets what comes for it.
    m.sub(subMessage(5), { batch: () => got.push('new batch'), end: () => got.push('new end') })
    line.takes.push(take([BATCH, batch(5, 0, 2)], [ENDED, ended(5, RETRY)]))
    m.turn()
    assert.deepEqual(got, ['old end', 'new batch', 'new end'])
  } finally {
    done()
  }
})

test('a batch of another group or resource than its reader\'s is refused', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    let got = 0
    m.sub(subMessage(5), { batch: () => { got++ }, end: () => {} })
    // The reader's SUB named group 0: a batch of group 1 is Node's fault.
    line.takes.push(take([BATCH, batch(5, 1, 1)]))
    assert.throws(() => m.turn(), /a batch of group 1 for sub 5, a reader of group 0/)
    line.takes.length = 0
    // And a batch of another resource's group 0.
    const other = batch(5, 0, 1)
    other[1] = (other[1] ?? 0) ^ 0xff
    line.takes.push(take([BATCH, other]))
    assert.throws(() => m.turn(), /a batch of group 0 for sub 5/)
    line.takes.length = 0
    assert.equal(got, 0)
    line.takes.push(take([BATCH, batch(5, 0, 1)]))
    m.turn()
    assert.equal(got, 1)
  } finally {
    done()
  }
})

test('a local reader is one SUB message, made by call 3, once a sub number', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    const msg = subMessage(7)
    assert.equal(m.sub(msg, { batch: () => {}, end: () => {} }), 7)
    assert.deepEqual(line.calls, [{ call: 'sub', body: msg }])
    assert.throws(() => m.sub(subMessage(7), { batch: () => {}, end: () => {} }), /sub 7 is already a reader's/)
    const notSub = msg.slice()
    notSub[0] = 0x33
    assert.throws(() => m.sub(notSub, { batch: () => {}, end: () => {} }), /one SUB message/)
    assert.equal(line.calls.length, 1)
  } finally {
    done()
  }
})

test('a take that does not read, or names what this main thread never made, throws', () => {
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: quiet() })
    const turn = (t: Uint8Array, why: RegExp): void => {
      line.takes.push(t)
      assert.throws(() => m.turn(), why)
      line.takes.length = 0
    }
    turn(Uint8Array.of(LEADERSHIP, 1, 0), /a head cut short/)
    turn(take([LEADERSHIP, leadership(0, true, 1)]).subarray(0, 12), /past the take's end/)
    turn(take([LEADERSHIP, Uint8Array.from([...leadership(0, true, 1), 0])]), /bytes after the term/)
    turn(take([LEADERSHIP, bytes((w) => { w.raw(ID); w.u16(0); w.u8(2); w.varint(1) })]), /a gained flag of 2/)
    turn(take([OPENED, Uint8Array.from([...opened(1), 0])]), /bytes after the row count/)
    turn(take([OPENED, bytes((w) => { w.varint(1); w.raw(ID); w.varint(1); w.u16(0); w.varint(2048); w.u16(0); w.u32(0); w.varint(0) })]), /a layout that ends at slot 2048/)
    turn(take([ENDED, Uint8Array.from([4, ...ended(5, RETRY).subarray(1)])]), /sub 4 with an END body for sub 5/)
    turn(take([2, leadership(0, true, 1)]), /kind 2: .*not an ASK/)
    // Kind 8 is read since S6, its rows handed on as bytes: one with none does not read.
    turn(take([8, notices(0, [])]), /kind 8: no row/)
    // Kind 9 is read since S5a: a leadership body is no answer (J-own holds the rest).
    turn(take([9, leadership(0, true, 1)]), /kind 9: .*not an ANSWER/)
    turn(take([4, leadership(0, true, 1)]), /kind 4: a kind slice 1a never gives/)
    turn(take([OPENED, opened(9)]), /resource 9 opened, which this main thread never opened/)
    turn(take([BATCH, batch(3, 0, 1)]), /a batch for sub 3/)
    turn(take([ENDED, ended(3, RETRY)]), /an end for sub 3/)
    turn(take([NOTICES, notices(0, [])]), /no notice/)
    m.open('orders')
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    turn(take([OPENED, opened(1)]), /resource 1 opened twice/)
  } finally {
    done()
  }
})

test('the shell founds a main thread with at least one voter', () => {
  assert.throws(() => new Main({ founding: { voters: 0 } }), /no voter/)
})
