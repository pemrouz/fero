// Gate 19, the codec guard's first half (client DESIGN 3.3): wire's golden files are the
// codec's oracle. For each file whose form the codec builds, a good file's meaning must encode
// to its bytes and its bytes decode to its meaning, all of them; a bad- file's bytes must be
// refused by the name it gives, leaving the reader where it was.
//
// Files are read as wire's own golden test reads them: the first line is `= ` and the meaning
// as one line of JSON; each line after is hex bytes, then `#` and the SHAPES field. A file of
// a form the codec does not build yet (the link messages, the tape) is counted as not built.
// A record's "mark" is bit 6 of its kind byte, which the client's writer sets from its numbers:
// for kinds 0 to 2 a good file's mark must match its stream's bit 63, and a skipped record
// keeps it among its kind byte's bits.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { Reader, Writer, Refused } from '../src/codec/num.ts'
import { readBytes, readText, putBytes, putText, utf8 } from '../src/codec/text.ts'
import { crc32 } from '../src/codec/crc.ts'
import { slotOfBytes, slotOfNumber, slotOfText } from '../src/codec/slot.ts'
import { putPosition, readPosition } from '../src/codec/version.ts'
import { putValue, readValue } from '../src/codec/value.ts'
import { type Change, type Step, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, readChange, typeOf } from '../src/codec/change.ts'
import { type LogRecord, type Numbers, type Outcome, isMarkStream, putOutcome, putRecord, readOutcome, readRecord, recordKind } from '../src/codec/record.ts'
import { type Head, putBatch, readBatch } from '../src/codec/batch.ts'
import { type Guard, putAskMark, putAskWrite, readAskItem, readAskWrite } from '../src/codec/ask.ts'

const GOLDEN = new URL('../../crates/wire/golden/', import.meta.url)

/** At least this many files are checked: every file of SHAPES 1 to 5 and an ask's items, at M1. */
const BUILT_AT_LEAST = 122

type J = any

const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
const unhex = (s: string): Uint8Array => {
  assert.match(s, /^([0-9a-f]{2})*$/, `"${s}" is not lowercase hex`)
  const out = new Uint8Array(s.length / 2)
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(2 * i, 2 * i + 2), 16)
  return out
}

/** A golden file's meaning and bytes, read as wire's golden test reads them. */
const parse = (name: string, text: string): { meaning: J, bytes: Uint8Array } => {
  const lines = text.split('\n')
  if (lines[lines.length - 1] === '') lines.pop()
  const first = lines[0] ?? ''
  assert.ok(first.startsWith('= '), `${name}:1: the first line is not "= " and the meaning`)
  const out: number[] = []
  for (let n = 1; n < lines.length; n++) {
    const line = lines[n] as string
    const at = `${name}:${n + 1}`
    const hash = line.indexOf('#')
    assert.ok(hash >= 0, `${at}: no "#" and SHAPES field`)
    assert.ok(line.slice(hash + 1).trimStart().startsWith('SHAPES '), `${at}: the field does not name SHAPES`)
    const tokens = line.slice(0, hash).split(/\s+/).filter((t) => t !== '')
    assert.ok(tokens.length > 0, `${at}: no bytes`)
    for (const t of tokens) {
      assert.match(t, /^[0-9a-f]{2}$/, `${at}: "${t}" is not two lowercase hex digits`)
      out.push(parseInt(t, 16))
    }
  }
  return { meaning: JSON.parse(first.slice(2)), bytes: Uint8Array.from(out) }
}

// The meaning's JSON to the codec's JavaScript, and back.

const valueOf = (j: J): unknown => {
  switch (j[0]) {
    case 'null': return null
    case 'undefined': return undefined
    case 'bool': return j[1]
    case 'int': return Number(j[1])
    case 'text': return j[1]
    case 'bytes': return unhex(j[1])
    case 'array': return (j[1] as J[]).map(valueOf)
    case 'object': {
      const o: Record<string, unknown> = {}
      for (const [k, v] of j[1] as [string, J][]) Object.defineProperty(o, k, { value: valueOf(v), writable: true, enumerable: true, configurable: true })
      return o
    }
    default: throw new Error(`a value of kind ${j[0]}`)
  }
}

const valueJson = (v: unknown): J => {
  if (v === null) return ['null']
  if (v === undefined) return ['undefined']
  if (typeof v === 'boolean') return ['bool', v]
  if (typeof v === 'number') return ['int', String(v)]
  if (typeof v === 'string') return ['text', v]
  if (v instanceof Uint8Array) return ['bytes', hex(v)]
  if (Array.isArray(v)) return ['array', v.map(valueJson)]
  return ['object', Object.keys(v as object).map((k) => [k, valueJson((v as Record<string, unknown>)[k])])]
}

const stepOf = (j: J): Step => j[0] === 'text' ? j[1] : Number(j[1])
const stepJson = (s: Step): J => typeof s === 'string' ? ['text', s] : ['number', String(s)]

const changeOf = (j: J): Change => ({
  type: j.type,
  rows: j.rows.map(stepOf),
  path: j.path.map(stepOf),
  at: j.at === null ? null : stepOf(j.at),
  value: j.type === 'remove' ? undefined : valueOf(j.value),
})
const changeJson = (c: Change): J => ({
  type: c.type,
  rows: c.rows.map(stepJson),
  path: c.path.map(stepJson),
  at: c.at === null ? null : stepJson(c.at),
  value: c.type === 'remove' ? null : valueJson(c.value),
})

const outcomeOf = (j: J): Outcome => j[0] === 'refusal' ? { kind: 'refusal', code: Number(j[1]) } : { kind: j[0] }
const outcomeJson = (o: Outcome): J => o.kind === 'refusal' ? ['refusal', String(o.code)] : [o.kind]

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
  return { seq: Number(j.seq), more: unhex(j.more), body, tail: unhex(j.tail) }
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
  return { seq: String(r.seq), more: hex(r.more), numbers, mark, body, tail: hex(r.tail) }
}

const partsOf = (j: J) => ({ epoch: Number(j.epoch), seq: Number(j.seq) })
const partsJson = (p: { epoch: number, seq: number }): J => ({ epoch: String(p.epoch), seq: String(p.seq) })

const guardOf = (j: J): Guard => {
  switch (j[0]) {
    case 'version': return { kind: 'version', version: partsOf(j[1]) }
    case 'equals': return { kind: 'equals', value: valueOf(j[1]) }
    case 'lock': return { kind: 'lock', name: j[1], token: partsOf(j[2]) }
    default: return { kind: j[0] }
  }
}
const guardJson = (g: Guard): J => {
  switch (g.kind) {
    case 'version': return ['version', partsJson(g.version)]
    case 'equals': return ['equals', valueJson(g.value)]
    case 'lock': return ['lock', g.name, partsJson(g.token)]
    default: return [g.kind]
  }
}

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
    write: (w, m) => putAskWrite(w, { change: changeOf(m.change), guard: guardOf(m.guard), marked: m.mark }),
    read: (r) => {
      const a = readAskWrite(r)
      return { change: changeJson(a.change), guard: guardJson(a.guard), mark: a.marked }
    },
  },
  'ask-mark': {
    write: (w, m) => putAskMark(w, Number(m.slot)),
    read: (r) => {
      const item = readAskItem(r)
      assert.equal(item.kind, 'mark', 'an ask-mark file read as a write')
      return { slot: String((item as { slot: number }).slot) }
    },
  },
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
}

const files = readdirSync(GOLDEN).filter((f) => f.endsWith('.txt')).sort()

test('every golden file of a form the codec builds encodes to its bytes, decodes to its meaning, or is refused by name', () => {
  const checked: string[] = []
  const checkedForms: string[] = []
  const marks: string[] = []
  const notBuilt: string[] = []
  for (const file of files) {
    const name = file.slice(0, -4)
    const { meaning, bytes } = parse(file, readFileSync(new URL(file, GOLDEN), 'utf8'))
    const form = FORMS[meaning.form as string]
    if (form === undefined) { notBuilt.push(name); continue }
    if (holdsMark(meaning) || name.includes('mark')) marks.push(name)
    const r = new Reader(bytes)
    if (typeof meaning.refused === 'string') {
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
    checked.push(name)
    checkedForms.push(meaning.form)
  }
  assert.ok(checked.length >= BUILT_AT_LEAST, `only ${checked.length} files checked, of ${BUILT_AT_LEAST} at least`)
  // Since M1, 19 files hold a mark or name one; every one is checked (C2m).
  assert.ok(marks.length >= 19, `only ${marks.length} files with a mark checked, of 19 at least`)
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
