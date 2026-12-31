// server/handler/ask.ts held to wire's golden files (server/DESIGN.md 2.9): each legal question's
// meaning, written by putQuestion, is its bytes, and the tests' strict reader (asks.ts) reads them
// back to that meaning; a root call's end reads back as the hand-in the kernel takes.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { encodeAskItem } from '../../client/src/codec/ask.ts'
import { GOLDEN, type J, parse, stepOf, valueOf, writeOf } from '../../client/test/golden.ts'
import { type Ended } from '../handler/end.ts'
import { putQuestion, putRootEnd } from '../handler/ask.ts'
import { NOTE } from '../handler/given.ts'
import { questions } from './asks.ts'
import { entries, readHand } from './hands.ts'
import { NOTES } from './notes.ts'

const valueBytes = (v: unknown): Uint8Array => {
  const w = new Writer(16)
  putValue(w, v)
  return w.copy()
}
const endOf = (j: J): Ended | null => j === null ? null
  : j[0] === 'ended' ? { code: 0, value: valueBytes(valueOf(j[1])) }
  : { code: Number(j[1]), value: valueBytes(valueOf(j[2])) }

const files = (start: string): string[] => fs.readdirSync(GOLDEN).filter((f) => f.startsWith(start) && f.endsWith('.txt')).sort()
const read = (f: string) => parse(f, fs.readFileSync(new URL(f, GOLDEN), 'utf8'))

test('each legal golden question: its meaning writes its bytes, and its bytes read back to its meaning', () => {
  const all = files('step-')
  assert.deepEqual(all.map((f) => f.slice(5, -4)), ['ends-empty', 'ends', 'look-behind', 'look', 'refused', 'wide'])
  for (const f of all) {
    const { meaning: m, bytes } = read(f)
    assert.equal(m.form, 'question', f)
    const w = new Writer(64)
    const q = { link: Number(m.link), ask: Number(m.ask), first: m.first as boolean, behind: m.behind as boolean, end: endOf(m.end) }
    const writes = (m.writes as J[]).map(writeOf)
    const reads = (m.reads as J[] ?? []).map(([what, key]) => ({ room: what === 'partition', key: (key as J[]).map(stepOf) }))
    putQuestion(w, q, writes.map((write) => encodeAskItem({ kind: 'write', write }).bytes), reads)
    assert.deepEqual(w.copy(), bytes, `${f}: the bytes written`)
    const [back, ...more] = questions(bytes)
    assert.equal(more.length, 0, f)
    assert.deepEqual([back!.link, back!.ask, back!.first, back!.behind], [q.link, q.ask, q.first, q.behind], `${f}: the head read`)
    assert.deepEqual(back!.end === null ? null : { code: back!.end.code, value: valueBytes(back!.end.value) }, q.end, `${f}: the end read`)
    assert.deepEqual([back!.writes.length, back!.reads], [writes.length, reads], `${f}: the writes and the reads`)
    assert.deepEqual(back!.writes.map((x) => [x.change, x.guard, x.ttl, x.op]), writes.map((x) => [x.change, x.guard, x.ttl, x.op]), f)
  }
})

test('the reader refuses every question wire refuses: each bad golden file', () => {
  const bad = files('bad-step-')
  assert.ok(bad.length >= 9, `${bad.length} bad question files`)
  for (const f of bad) {
    const { meaning, bytes } = read(f)
    assert.equal(typeof meaning.refused, 'string', f)
    assert.throws(() => questions(bytes), Error, f)
  }
})

const ended = (end: Ended, places: Parameters<typeof putRootEnd>[3] = null): Uint8Array => {
  const w = new Writer(64)
  putRootEnd(w, { link: 7, ask: 3 }, end, places)
  return w.copy()
}

test('a root call\'s end: of group "none", with its value or its code, and where its run\'s asks wrote', () => {
  const places = [{ slot: 5, at: { epoch: 0, seq: 9 } }]
  const value = readHand(ended({ code: 0, value: valueBytes('ok') }, places))
  assert.deepEqual([value.group, value.link, value.ask, value.outcome, value.places, value.changes], [0, 7, 3, { kind: 'ended', value: 'ok' }, places, []])
  assert.deepEqual(readHand(ended({ code: 0, value: valueBytes(null) })).places, null)
  assert.deepEqual(readHand(ended({ code: 56, value: valueBytes('boom') })).outcome, { kind: 'refused', code: 56, reason: 'boom' })
})

test('call 1\'s entries: an end with no flags, and the notes once, last', () => {
  const call = (...all: [number, number, Uint8Array][]): Uint8Array => {
    const w = new Writer(64)
    for (const [verb, flags, body] of all) { w.u32(0); w.u8(verb); w.u8(flags); w.u32(body.length); w.raw(body) }
    return w.copy()
  }
  const end = ended({ code: 0, value: valueBytes(1) }), notes = Uint8Array.of(7, 3, NOTE.time, 5)
  const got = entries(call([0, 0, end], [0, 0, end], [NOTES, 0, notes]))
  assert.deepEqual([got.own.length, got.hands.length, got.notes.length], [0, 2, 1])
  assert.throws(() => entries(call([0, 1, end])), /flags 1/)
  assert.throws(() => entries(call([NOTES, 0, notes], [0, 0, end])), /after the notes/)
  assert.throws(() => entries(call([NOTES, 0, notes], [NOTES, 0, notes])), /after the notes/)
})
