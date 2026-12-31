// server/handler/hand.ts held to wire's golden hand-in files (server/DESIGN.md 2.9): each legal file's
// meaning, written by putHandIn and putChange, is its bytes, and the tests' strict reader (hands.ts),
// the one J-run and the test world read hand-ins with, reads the bytes back to that meaning.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { type AskWrite, encodeAskItem } from '../../client/src/codec/ask.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { codeName } from '../../client/src/codec/code.ts'
import { GOLDEN, type J, parse, partsOf, unhex, valueOf, writeOf } from '../../client/test/golden.ts'
import { type HandOutcome, putChange, putHandIn } from '../handler/hand.ts'
import { entries, readHand } from './hands.ts'
import { NOTES } from './notes.ts'
import { NOTE } from '../handler/given.ts'

const valueBytes = (j: J): Uint8Array => {
  const w = new Writer(16)
  putValue(w, valueOf(j))
  return w.copy()
}
const placesOf = (j: J | undefined): SlotAt[] | null => j === undefined ? null : (j as J[]).map((p) => ({ slot: Number(p.slot), at: partsOf(p.at) }))
const outcomeOf = (j: J, places: SlotAt[] | null): HandOutcome =>
  j[0] === 'goes' ? { kind: 'goes' }
    : j[0] === 'ended' ? { kind: 'ended', value: valueBytes(j[1]), places }
    : { kind: 'refused', code: Number(j[1]), reason: valueBytes(j[2]) }

const files = fs.readdirSync(GOLDEN).filter((f) => f.startsWith('hand-') && f.endsWith('.txt')).sort()

test('each legal golden hand-in file: its meaning writes its bytes, and its bytes read back to its meaning', () => {
  assert.ok(files.length >= 17, `${files.length} hand-in files`)
  for (const f of files) {
    const { meaning: m, bytes } = parse(f, fs.readFileSync(new URL(f, GOLDEN), 'utf8'))
    assert.equal(m.form, 'hand-in', f)
    const w = new Writer(64)
    const head = { resource: unhex(m.resource), group: Number(m.group), link: Number(m.link), ask: Number(m.ask) }
    putHandIn(w, head, outcomeOf(m.outcome, placesOf(m.places)), m.changes.length, m.whole === true)
    for (const c of m.changes as J[]) {
      putChange(w, Number(c.number), encodeAskItem({ kind: 'write', write: writeOf(c) }).bytes)
    }
    assert.deepEqual(w.copy(), bytes, `${f}: the bytes written`)
    const back = readHand(bytes)
    assert.deepEqual([back.resource, back.group, back.link, back.ask], [head.resource, head.group, head.link, head.ask], `${f}: the head read`)
    assert.deepEqual(back.changes.map((c) => c.number), (m.changes as J[]).map((c) => Number(c.number)), `${f}: the numbers read`)
    assert.deepEqual(back.changes.map((c) => [c.write.ttl, c.write.op]), (m.changes as J[]).map((c) => [writeOf(c).ttl, writeOf(c).op]), `${f}: the ttls and ops read`)
    assert.equal(back.outcome.kind, m.outcome[0] === 'refused' ? 'refused' : m.outcome[0], `${f}: the outcome read`)
    assert.equal(back.whole, m.whole === true, `${f}: taken whole or not`)
    assert.deepEqual(back.places, placesOf(m.places), `${f}: the places read`)
  }
  assert.ok(files.includes('hand-whole-goes.txt'), 'a hand-in taken whole is among them')
  for (const f of ['ends', 'none-ends', 'whole-ends']) assert.ok(files.includes(`hand-${f}-placed.txt`), f)
  assert.ok(files.includes('hand-ttl-op.txt'), 'a write with a ttl and one with an op are among them')
  assert.ok(files.includes('hand-touch-room.txt'), 'and a touch and a room write')
})

test('the reader refuses every hand-in wire refuses: each bad golden file', () => {
  const bad = fs.readdirSync(GOLDEN).filter((f) => f.startsWith('bad-hand-') && f.endsWith('.txt')).sort()
  assert.ok(bad.length >= 30, `${bad.length} bad hand-in files`)
  for (const f of bad) {
    const { meaning, bytes } = parse(f, fs.readFileSync(new URL(f, GOLDEN), 'utf8'))
    assert.equal(typeof meaning.refused, 'string', f)
    assert.throws(() => readHand(bytes), Error, f)
  }
  // Taken whole with a check and on group "none" (spec/SURFACE.md 5.8 pick 7); bit 6 with no end, and
  // places on a refusal or past 16 (spec/METHODS.md pick 20); a touch and a room write in one taken whole (pick 23).
  for (const f of ['whole-check', 'whole-none', 'bit-6', 'refused-placed', 'placed-17', 'touch', 'room']) assert.ok(bad.includes(`bad-hand-${f}.txt`), f)
})

/** A hand-in on group 1 that ends as `outcome`, with these writes, numbered from 1. */
const handOf = (outcome: HandOutcome, writes: AskWrite[], whole = false): Uint8Array => {
  const w = new Writer(64)
  putHandIn(w, { resource: new Uint8Array(16), group: 1, link: 7, ask: 3 }, outcome, writes.length, whole)
  writes.forEach((write, k) => putChange(w, k + 1, encodeAskItem({ kind: 'write', write }).bytes))
  return w.copy()
}

test('the reader holds each law of a hand-in\'s changes at every place: any code but threw, any change that is marked or tied, and a touch or a room write in one taken whole', () => {
  const set: AskWrite = { change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }, guard: { kind: 'none' }, marked: false }
  const none = valueBytes(['undefined'])
  for (let code = 0; code < 256; code++) {
    for (const writes of [[], [set], [set, set]]) {
      const takes = codeName(code) !== null && (writes.length === 0 || codeName(code) === 'threw')
      const read = () => readHand(handOf({ kind: 'refused', code, reason: none }, writes))
      if (takes) assert.equal(read().changes.length, writes.length, `code ${code}`)
      else assert.throws(read, Error, `code ${code} with ${writes.length} changes`)
    }
  }
  // Each with whether a hand-in not taken whole holds it.
  const own: [AskWrite, RegExp, boolean][] = [
    [{ ...set, marked: true }, /marked/, false],
    [{ ...set, change: { ...set.change, value: undefined }, op: { kind: 'touch' } }, /touch/, true],
    [{ ...set, change: { ...set.change, value: {} }, room: true }, /room write/, true],
    [{ ...set, tie: true }, /tied/, false],
  ]
  for (const [write, why, reads] of own) {
    for (const writes of [[write], [write, set], [set, write], [set, set, write]]) {
      assert.throws(() => readHand(handOf({ kind: 'goes' }, writes, true)), why)
      const plain = () => readHand(handOf({ kind: 'goes' }, writes))
      if (reads) assert.equal(plain().changes.length, writes.length)
      else assert.throws(plain, why)
    }
  }
})

test('call 1\'s entries: a hand-in with no flags, and the notes once, last', () => {
  const call = (...all: [number, number, Uint8Array][]): Uint8Array => {
    const w = new Writer(64)
    for (const [verb, flags, body] of all) { w.u32(0); w.u8(verb); w.u8(flags); w.u32(body.length); w.raw(body) }
    return w.copy()
  }
  const hand = handOf({ kind: 'goes' }, []), notes = Uint8Array.of(7, 3, NOTE.time, 5)
  const read = entries(call([0, 0, hand], [0, 0, hand], [NOTES, 0, notes]))
  assert.deepEqual([read.own.length, read.hands.length, read.notes.length], [0, 2, 1])
  assert.throws(() => entries(call([0, 1, hand])), /flags 1/)
  assert.throws(() => entries(call([NOTES, 0, notes], [0, 0, hand])), /after the notes/)
  assert.throws(() => entries(call([NOTES, 0, notes], [NOTES, 0, notes])), /after the notes/)
})

test('putHandIn refuses a resource that is not 16 bytes', () => {
  assert.throws(() => putHandIn(new Writer(8), { resource: new Uint8Array(4), group: 0, link: 0, ask: 0 }, { kind: 'goes' }, 0), /16 bytes/)
})
