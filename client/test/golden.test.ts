// Gate 19, the codec guard's first half (client DESIGN 3.3): wire's golden files are the
// codec's oracle. For each file whose form the codec builds, a good file's meaning must encode
// to its bytes and its bytes decode to its meaning, all of them; a bad- file's bytes must be
// refused by the name it gives, leaving the reader where it was.
//
// Files are read as wire's own golden test reads them (golden.ts): the first line is `= ` and the
// meaning as one line of JSON; each line after is hex bytes, then `#` and the SHAPES field. A file of
// a form the codec does not build yet (the tape, which another lane brings) is counted as not
// built, so a new form does not turn this gate red before its code exists.
// A record's "mark" is bit 6 of its kind byte, which the client's writer sets from its numbers:
// for kinds 0 to 2 a good file's mark must match its stream's bit 63, and a skipped record
// keeps it among its kind byte's bits.
//
// The link messages' files are checked too (wire's tests/golden_link.rs): a frame, whose read
// walks its messages but reads no body; a whole cursor; and one whole message, its verb, flags
// and length, then its body, read by its verb's reader. A message's file must hold that message
// and nothing more (Trailing), as wire's test reads it.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { Reader, Writer, Refused } from '../src/codec/num.ts'
import { readBytes, readText, putBytes, putText, utf8 } from '../src/codec/text.ts'
import { crc32 } from '../src/codec/crc.ts'
import { slotOfNumber, slotOfText } from '../src/codec/slot.ts'
import { putPosition, readPosition } from '../src/codec/version.ts'
import { putValue, readValue } from '../src/codec/value.ts'
import { type Change, type Step, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, readChange, typeOf } from '../src/codec/change.ts'
import { type LogRecord, type Numbers, type Outcome, isMarkStream, readOutcome, recordKind } from '../src/codec/record.ts'
import { type Head, readBatch } from '../src/codec/batch.ts'
import { type Ask, type AskItem, type AskNumbers, type AskWrite, type Guard, type Op, putAsk, putAskMark, putAskWrite, readAsk, readAskItem, readAskWrite } from '../src/codec/ask.ts'
import { type Message, CAP, ANSWER, ASK, CREDIT, DELTA, END, HELLO, PING, SNAP, SUB, beginFrame, putMessage, readFrame, readMessage, sealFrame } from '../src/codec/frame.ts'
import { type EntryAt, type SlotAt, checkCursor, putCursor, readCursorLoose } from '../src/codec/cursor.ts'
import { putHello, readHello, readPing } from '../src/codec/link.ts'
import { type Answer, type CheckAnswer, readAnswer } from '../src/codec/answer.ts'
import { type Delta, type Snap, type Sub, type End, type LogRead, type Start, type Until, putCredit, putEnd, putSub, readDelta, readEnd, readSnap, readSub } from '../src/codec/flow.ts'
import { PAST_SAFE, hex, slotOfBytes } from './bytes.ts'
import { GOLDEN, type J, changeOf, parse, partsOf, stepOf, unhex, valueOf, writeOf } from './golden.ts'
import { putAnswer, putBatch, putDelta, putOutcome, putPing, putRecord, putSnap, readCredit, readRecord } from './server-half.ts'

/**
 * At least this many files are checked, so a folder that is not read whole is seen.
 */
const BUILT_AT_LEAST = 458

// The codec's values as the meaning's JSON, and the records and messages both ways; golden.ts has
// the way in for a value, a change and a write.

/** A float's bits as 16 hex digits, a NaN's in their one form. */
const floatBits = (n: number): string => {
  if (Number.isNaN(n)) return '7ff8000000000000'
  const v = new DataView(new ArrayBuffer(8))
  v.setFloat64(0, n)
  return v.getBigUint64(0).toString(16).padStart(16, '0')
}
/** Whether a number is tag 5's: a whole number of i32 other than -0. */
const isI32 = (n: number): boolean => Number.isInteger(n) && n >= -(2 ** 31) && n < 2 ** 31 && !Object.is(n, -0)

const valueJson = (v: unknown): J => {
  if (v === null) return ['null']
  if (v === undefined) return ['undefined']
  if (typeof v === 'boolean') return ['bool', v]
  if (typeof v === 'number') return isI32(v) ? ['int', String(v)] : ['float', floatBits(v)]
  if (typeof v === 'string') return ['text', v]
  if (v instanceof Uint8Array) return ['bytes', hex(v)]
  if (Array.isArray(v)) return ['array', v.map(valueJson)]
  return ['object', Object.keys(v as object).map((k) => [k, valueJson((v as Record<string, unknown>)[k])])]
}

const stepJson = (s: Step): J => typeof s === 'string' ? ['text', s] : ['number', String(s)]

const changeJson = (c: Change): J => ({
  type: c.type,
  rows: c.rows.map(stepJson),
  path: c.path.map(stepJson),
  at: c.at === null ? null : stepJson(c.at),
  value: c.type === 'remove' ? null : valueJson(c.value),
})

const outcomeOf = (j: J): Outcome =>
  j[0] === 'refusal' ? { kind: 'refusal', code: Number(j[1]) } : j[0] === 'room-nothing' ? { kind: 'nothing', room: true } : { kind: j[0] }
const outcomeJson = (o: Outcome): J =>
  o.kind === 'refusal' ? ['refusal', String(o.code)] : o.kind === 'nothing' && o.room === true ? ['room-nothing'] : [o.kind]

const recordOf = (j: J): LogRecord => {
  assert.equal(typeof j.mark, 'boolean', 'a record\'s mark is true or false')
  const n: Numbers | null = j.numbers === null ? null
    : j.mark === true ? { mark: true, stream: BigInt(j.numbers.stream), number: BigInt(j.numbers.number), floor: BigInt(j.numbers.floor) }
    : { stream: BigInt(j.numbers.stream), number: Number(j.numbers.number), floor: Number(j.numbers.floor) }
  if (n !== null) assert.equal(j.mark, isMarkStream(n.stream), 'a good record\'s mark is not its stream\'s bit 63')
  const body = j.body[0] === 'change' ? { kind: 'change' as const, numbers: n!, change: changeOf(j.body[1]) }
    : j.body[0] === 'outcome' ? { kind: 'outcome' as const, numbers: n!, rows: j.body[1].map(stepOf), outcome: outcomeOf(j.body[2]) }
    : j.body[0] === 'mark' ? { kind: 'mark' as const, numbers: n!, slot: Number(j.body[1]) }
    : { kind: 'skipped' as const, code: Number(j.body[1]), bits: j.mark === true ? HAS_MARK : 0 }
  const rec: LogRecord = { seq: Number(j.seq), more: unhex(j.more), body, tail: unhex(j.tail) }
  // An expiry's reason (kind 3), there only on one.
  if (j.reason !== undefined) rec.reason = j.reason
  return rec
}
const recordJson = (r: LogRecord): J => {
  const b = r.body
  const numbers = b.kind === 'skipped' ? null : { stream: String(b.numbers.stream), number: String(b.numbers.number), floor: String(b.numbers.floor) }
  const mark = b.kind === 'skipped' ? (b.bits & HAS_MARK) !== 0 : b.numbers.mark === true
  if (b.kind !== 'skipped') assert.equal(mark, isMarkStream(b.numbers.stream), 'numbers read whose mark is not the stream\'s bit 63')
  const body = b.kind === 'change' ? ['change', changeJson(b.change)]
    : b.kind === 'outcome' ? ['outcome', b.rows.map(stepJson), outcomeJson(b.outcome)]
    : b.kind === 'mark' ? ['mark', String(b.slot)]
    : ['skipped', String(b.code)]
  const j: J = { seq: String(r.seq), more: hex(r.more), numbers, mark, body, tail: hex(r.tail) }
  if (r.reason !== undefined) j.reason = r.reason
  return j
}

const partsJson = (p: { epoch: number, seq: number }): J => ({ epoch: String(p.epoch), seq: String(p.seq) })

const guardJson = (g: Guard): J => {
  switch (g.kind) {
    case 'version': return ['version', partsJson(g.version)]
    case 'equals': return ['equals', valueJson(g.value)]
    case 'lock': return ['lock', g.name, partsJson(g.token)]
    default: return [g.kind]
  }
}

const idOf = (j: J): Uint8Array => unhex(j)
const slotsOf = (j: J): SlotAt[] => (j as J[]).map((e) => ({ slot: Number(e.slot), at: partsOf(e.at) }))
const slotsJson = (s: readonly SlotAt[]): J => s.map((e) => ({ slot: String(e.slot), at: partsJson(e.at) }))
const nullOr = <T, U>(v: T | null, f: (v: T) => U): U | null => (v === null ? null : f(v))

const opJson = (o: Op): J => o.kind === 'bounded'
  ? ['bounded', { min: nullOr(o.min, (b) => valueJson(b.value)), max: nullOr(o.max, (b) => valueJson(b.value)) }]
  : [o.kind]
const writeJson = (w: AskWrite): J => {
  const j: J = { change: changeJson(w.change), guard: guardJson(w.guard), mark: w.marked }
  if (w.ttl !== undefined) j.ttl = String(w.ttl)
  if (w.tie === true) j.tie = true
  if (w.op !== undefined) j.op = opJson(w.op)
  if (w.room === true) j.room = true
  return j
}
const itemOf = (j: J): AskItem => j[0] === 'mark' ? { kind: 'mark', slot: Number(j[1]) } : { kind: 'write', write: writeOf(j[1]) }
const itemJson = (i: AskItem): J => i.kind === 'mark' ? ['mark', String(i.slot)] : ['write', writeJson(i.write)]

const askOf = (m: J): Ask => {
  const stream = BigInt(m.stream)
  const numbers: AskNumbers = isMarkStream(stream)
    ? { mark: true, stream, number: BigInt(m.number), floor: BigInt(m.floor), before: BigInt(m.before) }
    : { stream, number: Number(m.number), floor: Number(m.floor), before: Number(m.before) }
  assert.equal(Number(m.count), m.items.length, 'an ask\'s count is not its items\'')
  return {
    ask: Number(m.ask), kind: m.kind, resource: idOf(m.resource),
    check: nullOr(m.check, (c: J) => ({ name: c.name, version: Number(c.version), incarnation: Number(c.incarnation) })),
    numbers, copy: Number(m.copy), callId: Number(m.call_id), timeLeft: Number(m.time_left), stage: Number(m.stage),
    rows: m.rows.map(stepOf), path: m.path.map(stepOf),
    item: m.items.length === 0 ? null : itemOf(m.items[0]),
    // A batch's later writes.
    ...(m.items.length > 1 ? { more: m.items.slice(1).map(itemOf) } : {}),
    call: nullOr(m.call, (c: J) => ({ method: c.method, arg: valueOf(c.arg) })),
  }
}
const askJson = (a: Ask): J => ({
  ask: String(a.ask), kind: a.kind, resource: hex(a.resource),
  check: nullOr(a.check, (c) => ({ name: c.name, version: String(c.version), incarnation: String(c.incarnation) })),
  stream: String(a.numbers.stream), number: String(a.numbers.number), floor: String(a.numbers.floor),
  copy: String(a.copy), call_id: String(a.callId), time_left: String(a.timeLeft), before: String(a.numbers.before), stage: String(a.stage),
  rows: a.rows.map(stepJson), path: a.path.map(stepJson), count: a.item === null ? '0' : String(1 + (a.more?.length ?? 0)),
  items: a.item === null ? [] : [a.item, ...(a.more ?? [])].map(itemJson),
  call: nullOr(a.call, (c) => ({ method: c.method, arg: valueJson(c.arg) })),
})

const checkAnswerOf = (c: J): CheckAnswer => ({
  resource: idOf(c.resource), version: Number(c.version), incarnation: Number(c.incarnation),
  layout: c.layout.map((r: J) => ({ first: Number(r.first), len: Number(r.len), group: Number(r.group) })),
  groups: c.groups.map((g: J) => ({
    number: Number(g.number), incarnation: Number(g.incarnation), leader: Number(g.leader),
    members: g.members.map((m: J) => ({ peer: BigInt(m.peer), id: idOf(m.id), address: m.address })),
  })),
  shape: Number(c.shape) as CheckAnswer['shape'],
})
const checkAnswerJson = (c: CheckAnswer): J => ({
  resource: hex(c.resource), version: String(c.version), incarnation: String(c.incarnation),
  layout: c.layout.map((r) => ({ first: String(r.first), len: String(r.len), group: String(r.group) })),
  groups: c.groups.map((g) => ({
    number: String(g.number), incarnation: String(g.incarnation), leader: String(g.leader),
    members: g.members.map((m) => ({ peer: String(m.peer), id: hex(m.id), address: m.address })),
  })),
  shape: String(c.shape),
})

const answerOf = (m: J): Answer => ({
  ask: Number(m.ask), stage: Number(m.stage), code: Number(m.code), version: nullOr(m.version, partsOf), skipped: m.skipped,
  retryAfter: nullOr(m.retry_after, Number), where: m.where, current: nullOr(m.current, partsOf), reason: m.reason,
  result: nullOr(m.result, (v: J) => ({ value: valueOf(v) })), check: nullOr(m.check, checkAnswerOf),
  home: nullOr(m.home, Number), ...(m.grant === undefined ? {} : { grant: Number(m.grant) }),
  ...(m.places === undefined ? {} : { places: slotsOf(m.places) }), ...(m.item === undefined ? {} : { item: Number(m.item) }),
})
const answerJson = (a: Answer): J => ({
  ask: String(a.ask), stage: String(a.stage), code: String(a.code), version: nullOr(a.version, partsJson), skipped: a.skipped,
  retry_after: nullOr(a.retryAfter, String), where: a.where, current: nullOr(a.current, partsJson), reason: a.reason,
  result: nullOr(a.result, (r) => valueJson(r.value)), check: nullOr(a.check, checkAnswerJson),
  // A grant, the places and an item name themselves only when they ride, so a file of before reads as it did.
  home: nullOr(a.home, String), ...(a.grant == null ? {} : { grant: String(a.grant) }),
  ...(a.places == null ? {} : { places: slotsJson(a.places) }), ...(a.item === undefined ? {} : { item: String(a.item) }),
})

// An entry of a group's log: a SUB's and a log read's end with how many of its records were read, a SNAP's and an END's without.
const entryOf = (j: J): EntryAt => ({ epoch: Number(j.epoch), index: Number(j.index), count: Number(j.count ?? 0) })
const entryJson = (x: EntryAt): J => ({ epoch: String(x.epoch), index: String(x.index) })
const placeJson = (x: EntryAt): J => ({ ...entryJson(x), count: String(x.count) })

// A log read's start and end, as wire's golden test prints them: a kind, then what it names.
const startOf = (j: J): Start => j[0] === 'version' ? { kind: 'version', version: partsOf(j[1]) }
  : j[0] === 'back' ? { kind: 'back', count: Number(j[1]) }
  : j[0] === 'time' ? { kind: 'time', ms: Number(j[1]) }
  : { kind: j[0] }
const startJson = (s: Start): J => s.kind === 'version' ? ['version', partsJson(s.version)]
  : s.kind === 'back' ? ['back', String(s.count)]
  : s.kind === 'time' ? ['time', String(s.ms)]
  : [s.kind]
const untilOf = (j: J): Until => j[0] === 'place' ? { kind: 'place', place: slotsOf(j[1]) }
  : j[0] === 'version' ? { kind: 'version', version: partsOf(j[1]) }
  : j[0] === 'time' ? { kind: 'time', ms: Number(j[1]) }
  : j[0] === 'entry' ? { kind: 'entry', at: entryOf(j[1]) }
  : { kind: 'never' }
const untilJson = (u: Until): J => u.kind === 'place' ? ['place', slotsJson(u.place)]
  : u.kind === 'version' ? ['version', partsJson(u.version)]
  : u.kind === 'time' ? ['time', String(u.ms)]
  : u.kind === 'entry' ? ['entry', placeJson(u.at)]
  : ['never']
const logOf = (j: J): LogRead => ({ rows: j.rows.map(stepOf), path: j.path.map(stepOf), start: startOf(j.start), end: untilOf(j.end) })
const logJson = (l: LogRead): J => ({ rows: l.rows.map(stepJson), path: l.path.map(stepJson), start: startJson(l.start), end: untilJson(l.end) })
// A log read's body names itself only on a log read, so a file of before reads as it did.
const subOf = (m: J): Sub => ({
  sub: Number(m.sub), resource: idOf(m.resource), selector: Number(m.selector), mode: Number(m.mode), group: Number(m.group),
  cursor: slotsOf(m.cursor), key: nullOr(m.key, (k: J) => k.map(stepOf)), ...(m.log === undefined ? {} : { log: logOf(m.log) }), ...(m.fresh === undefined ? {} : { fresh: m.fresh }), ...(m.word === undefined ? {} : { word: m.word }), ...(m.past === undefined ? {} : { past: m.past }),
  ...(m.at === undefined ? {} : { at: entryOf(m.at) }),
})
const subJson = (s: Sub): J => ({
  sub: String(s.sub), resource: hex(s.resource), selector: String(s.selector), mode: String(s.mode), group: String(s.group),
  cursor: slotsJson(s.cursor), key: nullOr(s.key, (k) => k.map(stepJson)), ...(s.log === undefined ? {} : { log: logJson(s.log) }), ...(s.fresh === undefined ? {} : { fresh: s.fresh }), ...(s.word === undefined ? {} : { word: s.word }), ...(s.past === undefined ? {} : { past: s.past }),
  ...(s.at == null ? {} : { at: placeJson(s.at) }),
})
// A SNAP's meaning names `cut` and `piece` only when set; its cut row, last of its rows, has
// `whole` and `piece` in place of `value`.
const snapOf = (m: J): Snap => {
  const all: J[] = m.rows
  const cutRow = all.length > 0 && all[all.length - 1].whole !== undefined ? all[all.length - 1] : null
  return {
    sub: Number(m.sub), first: m.first, last: m.last, cut: m.cut === true, place: nullOr(m.place, slotsOf), at: m.at === undefined ? null : entryOf(m.at),
    piece: m.piece === undefined ? null : unhex(m.piece),
    rows: (cutRow === null ? all : all.slice(0, -1)).map((r: J) => ({ key: r.key.map(stepOf), version: partsOf(r.version), value: valueOf(r.value) })),
    head: cutRow === null ? null : { key: cutRow.key.map(stepOf), version: partsOf(cutRow.version), whole: Number(cutRow.whole), piece: unhex(cutRow.piece) },
  }
}
const snapJson = (s: Snap): J => ({
  sub: String(s.sub), first: s.first, last: s.last, ...(s.cut ? { cut: true } : {}), place: nullOr(s.place, slotsJson), ...(s.at === null ? {} : { at: entryJson(s.at) }),
  ...(s.piece === null ? {} : { piece: hex(s.piece) }),
  rows: [
    ...s.rows.map((r) => ({ key: r.key.map(stepJson), version: partsJson(r.version), value: valueJson(r.value) })),
    ...(s.head === null ? [] : [{ key: s.head.key.map(stepJson), version: partsJson(s.head.version), whole: String(s.head.whole), piece: hex(s.head.piece) }]),
  ],
})
// A whole link's DELTA is one whose runs say their index; the word, of no run, says so itself.
const deltaOf = (m: J): Delta => ({
  sub: Number(m.sub), touched: slotsOf(m.touched), whole: m.whole ?? m.runs[0]?.index !== undefined,
  runs: m.runs.map((r: J) => ({ timeStep: Number(r.time_step), index: Number(r.index ?? 0), records: r.records.map(recordOf) })),
})
const deltaJson = (d: Delta): J => ({
  sub: String(d.sub), touched: slotsJson(d.touched),
  runs: d.runs.map((r) => ({ time_step: String(r.timeStep), ...(d.whole ? { index: String(r.index) } : {}), records: r.records.map(recordJson) })),
  ...(d.whole && d.runs.length === 0 ? { whole: true } : {}),
})
const endOf = (m: J): End => ({ sub: Number(m.sub), code: Number(m.code), where: m.where, earliest: nullOr(m.earliest, slotsOf), ...(m.at === undefined ? {} : { at: entryOf(m.at) }) })
const endJson = (e: End): J => ({ sub: String(e.sub), code: String(e.code), where: e.where, earliest: nullOr(e.earliest, slotsJson), ...(e.at == null ? {} : { at: entryJson(e.at) }) })

/**
 * A form for one whole message of verb `verb`: written by `put`; read as wire's golden test reads
 * it, the message (its verb, flags and length), nothing after it, then its body by `read`. A
 * refused read leaves the reader where it was.
 */
const message = <T>(verb: number, of: (m: J) => T, put: (w: Writer, v: T) => void, read: (m: Message) => T, json: (v: T) => J): Form => ({
  write: (w, m) => put(w, of(m)),
  read: (r) => {
    const at = r.at
    try {
      const m = readMessage(r)
      if (!r.done()) throw new Refused('Trailing')
      assert.equal(m.verb, verb, 'a message of another verb')
      return json(read(m))
    } catch (e) {
      r.at = at
      throw e
    }
  },
})

const headOf = (j: J): Head => ({ resource: unhex(j.resource), group: Number(j.group), term: Number(j.term), base: Number(j.base), time: Number(j.time) })
const headJson = (h: Head): J => ({ resource: hex(h.resource), group: String(h.group), term: String(h.term), base: String(h.base), time: String(h.time) })

/**
 * Each form the codec builds: how a meaning is written, and how bytes are read back to a
 * meaning. A read takes a reader at the file's first byte; the test then checks it took every
 * byte. A meaning holds the form's fields, without "form".
 */
interface Form { write(w: Writer, m: J): void, read(r: Reader): J }

const FORMS: Record<string, Form> = {
  varint: {
    write: (w, m) => w.varintBig(BigInt(m.value)),
    read: (r) => ({ value: String(r.varintBig()) }),
  },
  int: {
    write: (w, m) => w.int(Number(m.value)),
    read: (r) => ({ value: String(r.int()) }),
  },
  u16: { write: (w, m) => w.u16(Number(m.value)), read: (r) => ({ value: String(r.u16()) }) },
  u32: { write: (w, m) => w.u32(Number(m.value)), read: (r) => ({ value: String(r.u32()) }) },
  u64: { write: (w, m) => w.u64(BigInt(m.value)), read: (r) => ({ value: String(r.u64()) }) },
  bytes: { write: (w, m) => putBytes(w, unhex(m.value)), read: (r) => ({ value: hex(readBytes(r)) }) },
  text: { write: (w, m) => putText(w, m.value), read: (r) => ({ value: readText(r) }) },
  crc: {
    write: (w, m) => { const b = unhex(m.covered); w.raw(b); assert.equal(crc32(b), Number(m.crc)); w.u32(Number(m.crc)) },
    read: (r) => {
      const covered = r.take(Math.max(0, r.left() - 4))
      const crc = r.u32()
      assert.equal(crc32(covered), crc, 'the checksum read is not the checksum of the bytes it covers')
      return { covered: hex(covered), crc: String(crc) }
    },
  },
  position: {
    write: (w, m) => putPosition(w, Number(m.epoch), Number(m.seq)),
    read: (r) => partsJson(readPosition(r)),
  },
  'slot-text': {
    write: (w, m) => {
      const t = new Writer()
      putText(t, m.payload)
      const payload = t.bytes().subarray(1)
      w.raw(payload)
      assert.equal(slotOfText(m.payload), slotOfBytes(payload))
      w.u16(slotOfText(m.payload))
    },
    read: (r) => {
      const payload = r.take(Math.max(0, r.left() - 2))
      const slot = r.u16()
      assert.equal(slotOfBytes(payload), slot, 'the slot read is not the slot of the payload')
      return { payload: utf8(payload), slot: String(slot) }
    },
  },
  'slot-number': {
    write: (w, m) => { w.varint(Number(m.payload)); w.u16(slotOfNumber(Number(m.payload))) },
    read: (r) => {
      const payload = r.take(Math.max(0, r.left() - 2))
      const slot = r.u16()
      assert.equal(slotOfBytes(payload), slot, 'the slot read is not the slot of the payload')
      const p = new Reader(payload)
      const n = p.varint()
      assert.ok(p.done(), 'bytes after the number\'s varint')
      assert.equal(slotOfNumber(n), slot)
      return { payload: String(n), slot: String(slot) }
    },
  },
  value: { write: (w, m) => putValue(w, valueOf(m.value)), read: (r) => ({ value: valueJson(readValue(r)) }) },
  change: {
    // As an ask's write reads it: a kind byte of record kind 0 with no mark and no more
    // flags, then the change (wire's golden test, Form::Change).
    write: (w, m) => {
      const c = changeOf(m)
      w.u8(changeBits(c))
      putChange(w, c)
    },
    read: (r) => {
      const at = r.at
      try {
        const kind = r.u8()
        if (recordKind(kind) !== 0 || kind & (HAS_MARK | HAS_MORE)) throw new Refused('BadKind')
        return changeJson(readChange(r, typeOf(kind), (kind & HAS_AT) !== 0))
      } catch (e) {
        r.at = at
        throw e
      }
    },
  },
  outcome: {
    write: (w, m) => putOutcome(w, m.rows.map(stepOf), outcomeOf(m.outcome)),
    read: (r) => {
      const o = readOutcome(r)
      return { rows: o.rows.map(stepJson), outcome: outcomeJson(o.outcome) }
    },
  },
  record: { write: (w, m) => putRecord(w, recordOf(m.record)), read: (r) => ({ record: recordJson(readRecord(r)) }) },
  batch: {
    write: (w, m) => putBatch(w, headOf(m.head), m.records.map(recordOf)),
    read: (r) => {
      // A batch is one entry's bytes: all that is left.
      const b = readBatch(r.b.subarray(r.at, r.end))
      r.at = r.end
      return { head: headJson(b.head), records: b.records.map(recordJson) }
    },
  },
  'ask-write': {
    write: (w, m) => putAskWrite(w, writeOf(m)),
    read: (r) => writeJson(readAskWrite(r)),
  },
  'ask-mark': {
    write: (w, m) => putAskMark(w, Number(m.slot)),
    read: (r) => {
      const item = readAskItem(r)
      assert.equal(item.kind, 'mark', 'an ask-mark file read as a write')
      return { slot: String((item as { slot: number }).slot) }
    },
  },
  frame: {
    write: (w, m) => {
      beginFrame(w)
      for (const x of m.messages) putMessage(w, { verb: Number(x.verb), flags: Number(x.flags), body: unhex(x.body) })
      sealFrame(w, Number(m.version))
    },
    read: (r) => {
      // A frame is one read of a stream's bytes: all that is left.
      const f = readFrame(r.b.subarray(r.at, r.end), CAP)
      r.at = r.end
      return { version: String(f.version), messages: f.messages.map((x) => ({ verb: String(x.verb), flags: String(x.flags), body: hex(x.body) })) }
    },
  },
  cursor: {
    write: (w, m) => putCursor(w, { resource: idOf(m.resource), incarnation: Number(m.incarnation), place: m.slots !== undefined ? slotsOf(m.slots)[0] as SlotAt : m.groups.map((g: J) => ({ group: Number(g.group), ...entryOf(g) })) }),
    read: (r) => {
      // As wire's golden reader: the cursor, then nothing after it (Trailing), then the client's
      // own check of the incarnation, last.
      const at = r.at
      const c = readCursorLoose(r)
      try {
        if (!r.done()) throw new Refused('Trailing')
        checkCursor(c)
      } catch (e) {
        r.at = at
        throw e
      }
      return { resource: hex(c.resource), incarnation: String(c.incarnation), ...('slot' in c.place ? { slots: slotsJson([c.place]) } : { groups: c.place.map((g) => ({ group: String(g.group), ...placeJson(g) })) }) }
    },
  },
  hello: message(HELLO,
    (m) => ({ project: m.project, version: Number(m.version), lowest: Number(m.lowest), role: m.role, member: idOf(m.member), disk: idOf(m.disk), nonce: idOf(m.nonce),
      hashes: m.hashes.map(idOf), folds: m.folds.map((f: J) => ({ schedule: BigInt(f.schedule), fold: BigInt(f.fold) })) }),
    putHello, (m) => readHello(m.body),
    (h) => ({ project: h.project, version: String(h.version), lowest: String(h.lowest), role: h.role, member: hex(h.member), disk: hex(h.disk), nonce: hex(h.nonce),
      hashes: h.hashes.map(hex), folds: h.folds.map((f: { schedule: bigint, fold: bigint }) => ({ schedule: String(f.schedule), fold: String(f.fold) })) })),
  ping: message(PING,
    (m) => ({ clock: Number(m.clock), draining: m.draining, retiring: m.retiring }),
    putPing, (m) => readPing(m.flags, m.body),
    (p) => ({ clock: String(p.clock), draining: p.draining, retiring: p.retiring })),
  ask: message(ASK, askOf, putAsk, (m) => readAsk(m.flags, m.body), askJson),
  answer: message(ANSWER, answerOf, putAnswer, (m) => readAnswer(m.flags, m.body), answerJson),
  sub: message(SUB, subOf, putSub, (m) => readSub(m.flags, m.body), subJson),
  snap: message(SNAP, snapOf, putSnap, (m) => readSnap(m.flags, m.body), snapJson),
  delta: message(DELTA, deltaOf, putDelta, (m) => readDelta(m.flags, m.body), deltaJson),
  end: message(END, endOf, putEnd, (m) => readEnd(m.flags, m.body), endJson),
  credit: message(CREDIT, (m) => ({ sub: Number(m.sub), bytes: Number(m.bytes) }), (w, c) => putCredit(w, c.sub, c.bytes), (m) => readCredit(m.body), (c) => ({ sub: String(c.sub), bytes: String(c.bytes) })),
}

/** A meaning with its "form" taken off, as the codec gives it back. */
const plain = (m: J): J => {
  const { form: _form, ...rest } = m
  return rest
}

/** Whether a meaning holds a mark, in a record, a write or a bare mark: counted, so the check sees them. */
const holdsMark = (m: J): boolean => {
  const has = (r: J): boolean => r !== null && typeof r === 'object' && r.mark === true
  return m.form === 'ask-mark' || has(m) || has(m.record) || (Array.isArray(m.records) && m.records.some(has))
    || (Array.isArray(m.runs) && m.runs.some((run: J) => run.records.some(has)))
    || (Array.isArray(m.items) && m.items.some((i: J) => i[0] === 'mark' || i[1].mark === true))
}

const files = readdirSync(GOLDEN).filter((f) => f.endsWith('.txt')).sort()

test('every golden file of a form the codec builds encodes to its bytes, decodes to its meaning, or is refused by name', () => {
  const checked: string[] = []
  const checkedForms: string[] = []
  const marks: string[] = []
  const notBuilt: string[] = []
  // Each file's fault is kept and all are named at the end, so one run shows every file a
  // change of wire's moved, not only the first.
  const faults: string[] = []
  for (const file of files) {
    const name = file.slice(0, -4)
    const { meaning, bytes } = parse(file, readFileSync(new URL(file, GOLDEN), 'utf8'))
    const form = FORMS[meaning.form as string]
    if (form === undefined) { notBuilt.push(name); continue }
    if (holdsMark(meaning) || name.includes('mark')) marks.push(name)
    const r = new Reader(bytes)
    try {
    if (PAST_SAFE.has(name)) {
      assert.equal(meaning.refused, undefined, `${name}: listed as past 2^53, but wire refuses it`)
      assert.throws(() => form.read(r), (e: unknown) => e instanceof Refused && e.why === 'UnsafeNumber', `${name}: not refused UnsafeNumber`)
      assert.equal(r.at, 0, `${name}: a refused read moved the reader`)
      const w = new Writer(0)
      assert.throws(() => form.write(w, meaning), (e: unknown) => e instanceof Refused && e.why === 'UnsafeNumber', `${name}: the writer took it`)
      assert.equal(w.n, 0, `${name}: a refused write left bytes`)
    } else if (typeof meaning.refused === 'string') {
      assert.throws(() => form.read(r), (e: unknown) => {
        assert.ok(e instanceof Refused, `${name}: threw ${String(e)}, not a refusal`)
        assert.equal(e.why, meaning.refused, `${name}: refused by another name`)
        return true
      }, `${name}: the bytes are not refused`)
      assert.equal(r.at, 0, `${name}: a refused read moved the reader`)
    } else {
      const w = new Writer(0)
      form.write(w, meaning)
      assert.equal(hex(w.bytes()), hex(bytes), `${name}: the meaning encodes to other bytes`)
      assert.deepEqual(form.read(r), plain(meaning), `${name}: the bytes decode to another meaning`)
      assert.ok(r.done(), `${name}: bytes are left after the meaning`)
    }
    } catch (e) {
      // A writer's refusal names no file, so the name goes before every fault that lacks it.
      const text = e instanceof Error ? e.message : String(e)
      faults.push(text.startsWith(`${name}:`) ? text : `${name}: ${text}`)
    }
    checked.push(name)
    checkedForms.push(meaning.form)
  }
  assert.deepEqual(faults, [], `${faults.length} golden files fail`)
  for (const name of PAST_SAFE) assert.ok(checked.includes(name), `${name}: listed as past 2^53, but no such file was checked`)
  assert.ok(checked.length >= BUILT_AT_LEAST, `only ${checked.length} files checked, of ${BUILT_AT_LEAST} at least`)
  // Every file that holds a mark or names one is checked (C2m).
  assert.ok(marks.length >= 25, `only ${marks.length} files with a mark checked, of 25 at least`)
  const formsChecked = new Set(checkedForms)
  for (const form of Object.keys(FORMS)) assert.ok(formsChecked.has(form), `no file of form ${form} was checked`)
  console.log(`golden: ${checked.length} checked, ${marks.length} of them with a mark, ${notBuilt.length} of forms not built yet`)
})

test('the golden reader refuses a line that is not bytes and a SHAPES field', () => {
  for (const line of ['80 01', '80 01 # field', '8 # SHAPES 1', 'GG # SHAPES 1', '80 1 # SHAPES 1', '# SHAPES 1']) {
    assert.throws(() => parse('plant', `= {}\n${line}`), `"${line}" was taken`)
  }
  const good = parse('plant', '= {"form":"varint","value":"128"}\n80 01  # SHAPES 1 varint\n02  # SHAPES 1 u8\n')
  assert.deepEqual(good.meaning, { form: 'varint', value: '128' })
  assert.equal(hex(good.bytes), '800102')
})

test('a planted wrong byte in a good file is caught, both ways', () => {
  const file = 'record-change.txt'
  const { meaning, bytes } = parse(file, readFileSync(new URL(file, GOLDEN), 'utf8'))
  const form = FORMS.record as Form
  const bent = bytes.slice()
  bent[bent.length - 1] = (bent[bent.length - 1] as number) ^ 1
  const w = new Writer(0)
  form.write(w, meaning)
  assert.notEqual(hex(w.bytes()), hex(bent))
  assert.notDeepEqual(form.read(new Reader(bent)), plain(meaning))
})
