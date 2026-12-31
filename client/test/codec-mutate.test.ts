// A seeded mutation check over the link forms (SHAPES 3.3, 7.1 to 7.6), as wire's
// tests/messages.rs makes one: every good frame, message and cursor file of wire's golden
// folder is changed byte by byte, each byte to eight values, and by seeded cuts, insertions and
// changes with its length (and a frame's checksum) made right, so the read gets past them. Each
// changed input is refused by a name of the codec's, never another throw, with the reader where
// it was; or it reads, and what it read writes back to the same bytes: one legal form. A frame's
// messages are each read by their verb's reader too, so a change inside a body is tested there
// as well as in a message file.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { Reader, Writer, Refused } from '../src/codec/num.ts'
import { crc32, crcUpdate } from '../src/codec/crc.ts'
import { type Message, ASK, ANSWER, CREDIT, DELTA, END, HEAD, HELLO, PING, SNAP, SUB, beginFrame, readFrame, readMessage, sealFrame } from '../src/codec/frame.ts'
import { checkCursor, putCursor, readCursorLoose } from '../src/codec/cursor.ts'
import { putHello, readHello, readPing } from '../src/codec/link.ts'
import { putAsk, readAsk } from '../src/codec/ask.ts'
import { readAnswer } from '../src/codec/answer.ts'
import { putCredit, putEnd, putSub, readDelta, readEnd, readSnap, readSub } from '../src/codec/flow.ts'
import { PAST_SAFE, hex, lcg } from './bytes.ts'
import { putAnswer, putDelta, putPing, putSnap, readCredit } from './server-half.ts'

const GOLDEN = new URL('../../crates/wire/golden/', import.meta.url)

/** A golden file's form and bytes: the meaning line's form, then each line's hex before its `#`. */
const load = (file: string): { form: string, bytes: Uint8Array } => {
  const lines = readFileSync(new URL(file, GOLDEN), 'utf8').split('\n').filter((l) => l !== '')
  const form = JSON.parse((lines[0] as string).slice(2)).form as string
  const out: number[] = []
  for (const line of lines.slice(1)) for (const t of line.slice(0, line.indexOf('#')).split(/\s+/)) if (t !== '') out.push(parseInt(t, 16))
  return { form, bytes: Uint8Array.from(out) }
}

/** Reads one message's body by its verb's reader, and gives what writes the message back. */
const readBody = (m: Message): ((w: Writer) => void) => {
  switch (m.verb) {
    case HELLO: { const v = readHello(m.body); return (w) => putHello(w, v) }
    case PING: { const v = readPing(m.flags, m.body); return (w) => putPing(w, v) }
    case ASK: { const v = readAsk(m.flags, m.body); return (w) => putAsk(w, v) }
    case ANSWER: { const v = readAnswer(m.flags, m.body); return (w) => putAnswer(w, v) }
    case SUB: { const v = readSub(m.flags, m.body); return (w) => putSub(w, v) }
    case SNAP: { const v = readSnap(m.flags, m.body); return (w) => putSnap(w, v) }
    case DELTA: { const v = readDelta(m.flags, m.body); return (w) => putDelta(w, v) }
    case CREDIT: { const v = readCredit(m.body); return (w) => putCredit(w, v.sub, v.bytes) }
    case END: { const v = readEnd(m.flags, m.body); return (w) => putEnd(w, v) }
    // A client only writes a LOOKUP and only reads a LISTING, so neither has a pair to hold here.
    default: throw new Refused('VerbNotYet')
  }
}

/**
 * Reads `b` as `form`, and gives what writes back what it read: a refused read throws its
 * refusal; the write is the caller's, so a writer that refuses what its read took is a failure.
 */
const readAs = (form: string, b: Uint8Array): ((w: Writer) => void) => {
  if (form === 'frame') {
    const f = readFrame(b)
    // Each message by its verb's writer, from what its verb's reader read.
    const puts = f.messages.map(readBody)
    return (w) => {
      beginFrame(w)
      for (const put of puts) put(w)
      sealFrame(w, f.version)
    }
  }
  // The two reads that take a reader leave it where it was when they refuse.
  const r = new Reader(b)
  const unmoved = <T>(read: (r: Reader) => T): T => {
    try {
      return read(r)
    } catch (e) {
      assert.equal(r.at, 0, 'a refused read moved the reader')
      throw e
    }
  }
  if (form === 'cursor') {
    // As wire's golden reader: the cursor, then Trailing, then the client's own check, last.
    const c = unmoved(readCursorLoose)
    if (!r.done()) throw new Refused('Trailing')
    checkCursor(c)
    return (w) => putCursor(w, c)
  }
  const m = unmoved(readMessage)
  if (!r.done()) throw new Refused('Trailing')
  return readBody(m)
}

test('every changed link form is refused by name or reads in its one legal form', () => {
  const files = readdirSync(GOLDEN).filter((f) => /^(frame|msg|cursor)-.*\.txt$/.test(f)).sort()
  // At least 2 cursors, 3 frames and 52 messages.
  assert.ok(files.length >= 57, `only ${files.length} good link files, of 57 at least`)
  const next = lcg(19)
  let refused = 0
  let read = 0
  const names = new Map<string, number>()
  /** Reads `b`, and gives the refusal's name, or null when it read and wrote back the same bytes. */
  const check = (file: string, form: string, b: Uint8Array): string | null => {
    let put: (w: Writer) => void
    try {
      put = readAs(form, b)
    } catch (e) {
      assert.ok(e instanceof Refused, `${file} ${hex(b)}: threw ${String(e)}, not a refusal`)
      names.set(e.why, (names.get(e.why) ?? 0) + 1)
      refused++
      return e.why
    }
    const w = new Writer(0)
    assert.doesNotThrow(() => put(w), `${file} ${hex(b)}: read, but its writer refuses what was read`)
    assert.equal(hex(w.bytes()), hex(b), `${file}: read, then written as other bytes`)
    read++
    return null
  }
  for (const file of files) {
    const { form: meaning, bytes } = load(file)
    const form = meaning === 'frame' || meaning === 'cursor' ? meaning : 'message'
    // The file as it stands reads, but where it holds a number past 2^53 the client keeps as a
    // JavaScript number: then it is refused by the client's own name.
    const name = file.slice(0, -4)
    assert.equal(check(file, form, bytes), PAST_SAFE.has(name) ? 'UnsafeNumber' : null, `${file}: the good file as it stands`)
    for (let i = 0; i < bytes.length; i++) {
      const x = bytes[i] as number
      for (const v of [0, 1, 0x7f, 0x80, 0xff, x ^ 1, x ^ 0x80, (x + 1) & 0xff]) {
        const b = bytes.slice()
        b[i] = v
        check(file, form, b)
      }
    }
    for (let k = 0; k < 200; k++) {
      const b = Array.from(bytes)
      const op = next() % 3
      const at = next() % (b.length + 1)
      if (op === 0) b.splice(Math.min(at, b.length - 1), 1 + (next() % 3))
      else if (op === 1) b.splice(at, 0, ...Array.from({ length: 1 + (next() % 4) }, () => next() & 0xff))
      else b[Math.min(at, b.length - 1)] = next() & 0xff
      const u = Uint8Array.from(b)
      const view = new DataView(u.buffer)
      // The length made right, and a frame's checksum, so the change reaches the fields past them.
      if (form === 'message' && u.length >= 6) view.setUint32(2, u.length - 6, true)
      if (form === 'frame' && u.length >= HEAD) {
        view.setUint32(4, u.length - HEAD, true)
        view.setUint32(8, crcUpdate(crc32(u, 0, 8), u, HEAD, u.length), true)
      }
      check(file, form, u)
    }
  }
  // Every good file reads, and the changes reach most of the names the forms refuse by.
  assert.ok(read > files.length && refused > 10 * files.length, `${read} read, ${refused} refused`)
  const asserted = ['PastEnd', 'Trailing', 'BadCrc', 'BadVerb', 'VerbNotYet', 'BadFlags', 'BadCode', 'BadCursor', 'BadSlot', 'NotZero', 'BadMark', 'BadLayout', 'BadCount', 'MustUnderstand', 'LongVarint', 'UnsafeNumber', 'BadLength', 'TooBig']
  for (const why of asserted) assert.ok(names.has(why), `no change was refused ${why}`)
  console.log(`mutate: ${files.length} files, ${read + refused} inputs, ${read} read, ${refused} refused by ${names.size} names (${asserted.length} asserted), ${names.get('UnsafeNumber') ?? 0} UnsafeNumber`)
})
