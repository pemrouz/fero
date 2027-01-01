// server/handler/ask.ts held to wire's golden files (server/DESIGN.md 2.9): each legal question's
// meaning, written by putQuestion, is its bytes, and the tests' strict reader (asks.ts) reads them
// back to that meaning; and each root call's end the same way (entries.ts).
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
import { entries, readRootEnd } from './entries.ts'
import { NOTES } from '../../debug/entries.ts'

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
  assert.deepEqual(all.map((f) => f.slice(5, -4)), ['ends-empty', 'ends', 'look-behind', 'look-place', 'look', 'refused', 'wide'])
  for (const f of all) {
    const { meaning: m, bytes } = read(f)
    assert.equal(m.form, 'question', f)
    const w = new Writer(64)
    const q = { link: Number(m.link), ask: Number(m.ask), first: m.first as boolean, behind: m.behind as boolean, end: endOf(m.end) }
    const writes = (m.writes as J[]).map(writeOf)
    const reads = (m.reads as J[] ?? []).map(([what, key, path]) => ({ room: what === 'partition', key: (key as J[]).map(stepOf), path: (path as J[] ?? []).map(stepOf) }))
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
  assert.ok(bad.length >= 10, `${bad.length} bad question files`)
  for (const f of bad) {
    const { meaning, bytes } = read(f)
    assert.equal(typeof meaning.refused, 'string', f)
    assert.throws(() => questions(bytes), Error, f)
  }
})

test('each golden root call\'s end: a legal one\'s meaning writes its bytes and reads back, and the reader refuses each bad one', () => {
  const all = files('root-end')
  assert.equal(all.length, 3)
  for (const f of all) {
    const { meaning: m, bytes } = read(f)
    const w = new Writer(64)
    const places = m.places === null ? null : (m.places as { slot: string, at: { epoch: string, seq: string } }[]).map((x) => ({ slot: Number(x.slot), at: { epoch: Number(x.at.epoch), seq: Number(x.at.seq) } }))
    const end = endOf(m.end) as Ended
    putRootEnd(w, { link: Number(m.link), ask: Number(m.ask) }, end, places)
    assert.deepEqual(w.copy(), bytes, `${f}: the bytes written`)
    const { outcome: o, ...rest } = readRootEnd(bytes)
    assert.deepEqual(rest, { link: Number(m.link), ask: Number(m.ask), places }, f)
    assert.deepEqual(o.kind === 'ended' ? { code: 0, value: valueBytes(o.value) } : { code: o.code, value: valueBytes(o.reason) }, end, `${f}: the end read`)
  }
  const bad = files('bad-root-end-')
  assert.ok(bad.length >= 6, `${bad.length} bad files`)
  for (const f of bad) assert.throws(() => readRootEnd(read(f).bytes), Error, f)
})

test('call 1\'s entries: an end with no flags, and the notes once, last', () => {
  const call = (...all: [number, number, Uint8Array][]): Uint8Array => {
    const w = new Writer(64)
    for (const [verb, flags, body] of all) { w.u32(0); w.u8(verb); w.u8(flags); w.u32(body.length); w.raw(body) }
    return w.copy()
  }
  const { bytes: end } = read('root-end.txt'), notes = Uint8Array.of(7, 3, NOTE.time, 5)
  const got = entries(call([0, 0, end], [0, 0, end], [NOTES, 0, notes]))
  assert.deepEqual([got.own.length, got.ends.length, got.notes.length], [0, 2, 1])
  assert.throws(() => entries(call([0, 1, end])), /flags 1/)
  assert.throws(() => entries(call([NOTES, 0, notes], [0, 0, end])), /after the notes/)
  assert.throws(() => entries(call([NOTES, 0, notes], [NOTES, 0, notes])), /after the notes/)
})
