// server/hand.ts held to wire's golden hand-in files (server/DESIGN.md 2.9, as built at S7, S7a,
// item 10): each legal file's meaning, written by putHandIn and putChange, is its bytes, and the
// stub's strict reader, the one J-run reads hand-ins with, reads the bytes back to that meaning.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { type AskWrite, type Guard, type Op, encodeAskItem } from '../../client/src/codec/ask.ts'
import type { Change, Step } from '../../client/src/codec/change.ts'
import { codeName } from '../../client/src/error.ts'
import { type HandOutcome, putChange, putHandIn } from '../hand.ts'
import { readHand } from './stub.ts'

const GOLDEN = new URL('../../crates/wire/golden/', import.meta.url)

type J = any

const unhex = (s: string): Uint8Array => Uint8Array.from(s.match(/../g) ?? [], (h) => parseInt(h, 16))

/** A golden file's meaning and bytes, as wire's golden test reads them. */
const parse = (text: string): { meaning: J, bytes: Uint8Array } => {
  const lines = text.split('\n').filter((l) => l !== '')
  const bytes: number[] = []
  for (const line of lines.slice(1)) {
    for (const t of line.slice(0, line.indexOf('#')).split(/\s+/).filter((x) => x !== '')) bytes.push(parseInt(t, 16))
  }
  return { meaning: JSON.parse((lines[0] as string).slice(2)), bytes: Uint8Array.from(bytes) }
}

const valueOf = (j: J): unknown => {
  switch (j[0]) {
    case 'null': return null
    case 'undefined': return undefined
    case 'bool': return j[1]
    case 'int': return Number(j[1])
    case 'text': return j[1]
    case 'array': return (j[1] as J[]).map(valueOf)
    case 'object': return Object.fromEntries((j[1] as [string, J][]).map(([k, v]) => [k, valueOf(v)]))
    default: throw new Error(`a value of kind ${j[0]}`)
  }
}
const valueBytes = (j: J): Uint8Array => {
  const w = new Writer(16)
  putValue(w, valueOf(j))
  return w.copy()
}
const stepOf = (j: J): Step => (j[0] === 'text' ? j[1] : Number(j[1]))
const changeOf = (j: J): Change => ({
  type: j.type, rows: j.rows.map(stepOf), path: j.path.map(stepOf), at: j.at === null ? null : stepOf(j.at),
  value: j.type === 'remove' ? undefined : valueOf(j.value),
})
const guardOf = (j: J): Guard => {
  switch (j[0]) {
    case 'version': return { kind: 'version', version: { epoch: Number(j[1].epoch), seq: Number(j[1].seq) } }
    case 'equals': return { kind: 'equals', value: valueOf(j[1]) }
    default: return { kind: j[0] } as Guard
  }
}
const boundOf = (j: J): { value: unknown } | null => (j === null ? null : { value: valueOf(j) })
const opOf = (j: J): Op =>
  j[0] === 'bounded' ? { kind: 'bounded', min: boundOf(j[1].min), max: boundOf(j[1].max) } : { kind: j[0] }
/** A change's write: its change and guard, and its ttl and op, each only when the file has it. */
const writeOf = (c: J): AskWrite => ({
  change: changeOf(c.change), guard: guardOf(c.guard), marked: false,
  ...(c.ttl === undefined ? {} : { ttl: Number(c.ttl) }), ...(c.op === undefined ? {} : { op: opOf(c.op) }),
})
const outcomeOf = (j: J): HandOutcome =>
  j[0] === 'goes' ? { kind: 'goes' }
    : j[0] === 'ended' ? { kind: 'ended', value: valueBytes(j[1]) }
    : { kind: 'refused', code: Number(j[1]), reason: valueBytes(j[2]) }

const files = fs.readdirSync(GOLDEN).filter((f) => f.startsWith('hand-') && f.endsWith('.txt')).sort()

test('each legal golden hand-in file: its meaning writes its bytes, and its bytes read back to its meaning', () => {
  assert.ok(files.length >= 17, `${files.length} hand-in files`)
  for (const f of files) {
    const { meaning: m, bytes } = parse(fs.readFileSync(new URL(f, GOLDEN), 'utf8'))
    assert.equal(m.form, 'hand-in', f)
    const w = new Writer(64)
    const head = { resource: unhex(m.resource), group: Number(m.group), link: Number(m.link), ask: Number(m.ask) }
    putHandIn(w, head, outcomeOf(m.outcome), m.changes.length, m.whole === true)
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
  }
  assert.ok(files.includes('hand-whole-goes.txt'), 'a hand-in taken whole is among them')
  assert.ok(files.includes('hand-ttl-op.txt'), 'a write with a ttl and one with an op are among them')
})

test('the stub refuses every hand-in wire refuses: each bad golden file', () => {
  const bad = fs.readdirSync(GOLDEN).filter((f) => f.startsWith('bad-hand-') && f.endsWith('.txt')).sort()
  assert.ok(bad.length >= 30, `${bad.length} bad hand-in files`)
  for (const f of bad) {
    const { meaning, bytes } = parse(fs.readFileSync(new URL(f, GOLDEN), 'utf8'))
    assert.equal(typeof meaning.refused, 'string', f)
    assert.throws(() => readHand(bytes), Error, f)
  }
  // Taken whole with a check, on group "none", and bit 6 (spec/SURFACE.md 5.8 pick 7); a touch and a room write.
  for (const f of ['whole-check', 'whole-none', 'bit-6', 'touch', 'room']) assert.ok(bad.includes(`bad-hand-${f}.txt`), f)
})

/** A hand-in on group 1 that ends as `outcome`, with these writes, numbered from 1. */
const handOf = (outcome: HandOutcome, writes: AskWrite[]): Uint8Array => {
  const w = new Writer(64)
  putHandIn(w, { resource: new Uint8Array(16), group: 1, link: 7, ask: 3 }, outcome, writes.length)
  writes.forEach((write, k) => putChange(w, k + 1, encodeAskItem({ kind: 'write', write }).bytes))
  return w.copy()
}

test('the stub holds each law of a hand-in\'s changes at every place: any code but threw, and any change that is marked, a touch or a room write', () => {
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
  const own: [AskWrite, RegExp][] = [
    [{ ...set, marked: true }, /marked/],
    [{ ...set, change: { ...set.change, value: undefined }, op: { kind: 'touch' } }, /touch/],
    [{ ...set, change: { ...set.change, value: {} }, room: true }, /room write/],
  ]
  for (const [write, why] of own) {
    for (const writes of [[write], [write, set], [set, write], [set, set, write]]) {
      assert.throws(() => readHand(handOf({ kind: 'goes' }, writes)), why)
    }
  }
})

test('putHandIn refuses a resource that is not 16 bytes', () => {
  assert.throws(() => putHandIn(new Writer(8), { resource: new Uint8Array(4), group: 0, link: 0, ask: 0 }, { kind: 'goes' }, 0), /16 bytes/)
})
