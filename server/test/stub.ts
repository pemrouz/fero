// A scripted line for the main thread's tables (server/DESIGN.md 5.3, J-turn and J-open): it
// keeps every call, gives each open the next resource number, and gives the takes queued for
// it, then 0. Items are made by hand, in SHAPES 10.3's bytes. A hand-in is read as Node reads
// it, own asks each a local link and a whole ASK, and gives their count. So is a run's
// hand-in, verb 0 and SHAPES 10.2's bytes, read strictly here.
import { NOTES, type Note, readNotes } from './notes.ts'
import { Main, useMain } from '../main.ts'
import { installLine, uninstallLine, type FieldList, type Line, type ReadQuery } from '../line.ts'
import { install, seeded, uninstall } from '../../client/src/world.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putEnd, putSub, LOG, WHOLE } from '../../client/src/codec/flow.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { type Ask, type AskWrite, beginAsk, encodeAskCall, putAskBody, readAsk, readAskWrite } from '../../client/src/codec/ask.ts'
import { type Answer, hasHome, putAnswer } from '../../client/src/codec/answer.ts'
import { endMessage } from '../../client/src/codec/frame.ts'
import { readValue } from '../../client/src/codec/value.ts'
import type { Step } from '../../client/src/codec/change.ts'
import { THREW, codeName } from '../../client/src/codec/code.ts'
import { MORE } from '../items.ts'
import { putBatch } from '../../client/test/server-half.ts'

/** One call the line took: its name and what it was given. */
export type Call =
  | { call: 'take' } | { call: 'handIn', len: number, own: Own[], hands: Hand[], notes: Note[] } | { call: 'sub', body: Uint8Array }
  | { call: 'open', name: string, opts: Uint8Array } | { call: 'close', res: number } | { call: 'fresh', res: number }
  | { call: 'read', res: number, q: ReadQuery } | { call: 'listen', res: number, on: boolean, fields: FieldList | null }
  | { call: 'other', name: string }

export const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)

/** One own ask of a hand-in: its local link, its message's verb and flags, and its ASK read. */
export interface Own { link: number, verb: number, flags: number, ask: Ask }

/** A run's hand-in (SHAPES 10.2), read: its head, how the turn ended, its changes. */
export interface Hand {
  resource: Uint8Array
  group: number
  link: number
  ask: number
  outcome: { kind: 'goes' } | { kind: 'ended', value: unknown } | { kind: 'refused', code: number, reason: unknown }
  /** Field 3's bit 7: its changes taken whole, all or none (spec/SURFACE.md 5.8 pick 7). */
  whole: boolean
  changes: { number: number, write: AskWrite }[]
}

/**
 * One hand-in's bytes, read strictly, as Node's reader does (SHAPES 10.2): every byte, each
 * change's number above the one before, and each of the page's laws on a hand-in's own fields.
 */
export const readHand = (b: Uint8Array): Hand => {
  const r = new Reader(b)
  const resource = r.take(16).slice()
  const group = r.u16()
  const link = r.u32()
  const ask = r.varint()
  const byte = r.u8()
  // Bit 7: taken whole, never on group "none", all 18 bytes of field 1 zero (SHAPES 10.2).
  const whole = (byte & 0x80) !== 0
  const none = group === 0 && resource.every((x) => x === 0)
  if (whole && none) throw new Error('a hand-in taken whole on group "none"')
  const o = byte & 0x7f
  const outcome: Hand['outcome'] = o === 0 ? { kind: 'goes' }
    : o === 1 ? { kind: 'ended', value: readValue(r) }
    : o === 2 ? { kind: 'refused', code: r.u8(), reason: readValue(r) }
    : (() => { throw new Error(`a hand-in of outcome ${o}`) })()
  if (outcome.kind === 'refused' && codeName(outcome.code) === null) throw new Error(`a hand-in refused with code ${outcome.code}, which SHAPES 11.7 does not name`)
  if (none && outcome.kind === 'goes') throw new Error('group "none" with outcome 0')
  // Field 7: a whole hand-in's checks, 0 while no kind of them is drawn.
  if (whole && r.varint() !== 0) throw new Error('a whole hand-in with a check')
  const count = r.varint()
  if (count !== 0 && none) throw new Error('group "none" with a change')
  // `threw` is the only refusal that comes with changes.
  if (count !== 0 && outcome.kind === 'refused' && outcome.code !== THREW) throw new Error(`a change after a refusal of code ${outcome.code}`)
  const changes: Hand['changes'] = []
  for (let k = 0; k < count; k++) {
    const number = r.varint()
    if (number <= (changes[changes.length - 1]?.number ?? 0)) throw new Error(`a change numbered ${number}`)
    const write = readAskWrite(r)
    if (write.marked === true) throw new Error('a hand-in\'s change that is marked (BadMark)')
    // A handler's room write is an own ask: wire's hand-in reader refuses one (BadRoom).
    if (write.room === true) throw new Error('a hand-in\'s change that is a room write (BadRoom)')
    // Nor a touch (BadOp): its record would hold the row's value, which a hand-in's cap cannot count.
    if (write.op?.kind === 'touch') throw new Error('a hand-in\'s change that is a touch (BadOp)')
    // Nor a tie (BadKind): a handler's stream has no lease (spec/SURFACE.md 5.17 pick 1).
    if (write.tie === true) throw new Error('a hand-in\'s change that is tied to a session (BadKind)')
    changes.push({ number, write })
  }
  if (!r.done()) throw new Error('bytes after a hand-in\'s last change')
  return { resource, group, link, ask, outcome, whole, changes }
}

/** A call 1's entries, read strictly as Node reads them: each a local link, then a whole message, a hand-in or the notes. */
export const entries = (b: Uint8Array): { own: Own[], hands: Hand[], notes: Note[] } => {
  const own: Own[] = []
  const hands: Hand[] = []
  const notes: Note[] = []
  const r = new Reader(b)
  while (!r.done()) {
    const link = r.u32()
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    if (verb === 0 || verb === NOTES) {
      if (flags !== 0) throw new Error(`a hand-in entry with flags ${flags}`)
      if (verb === 0) hands.push(readHand(body))
      else if (notes.length > 0) throw new Error('two entries of notes')
      else notes.push(...readNotes(body))
    } else {
      own.push({ link, verb, flags, ask: readAsk(flags, body) })
    }
  }
  return { own, hands, notes }
}

export class Script implements Line {
  readonly calls: Call[] = []
  readonly takes: Uint8Array[] = []
  #next = 1
  /** How many asks of each hand-in the line leaves untaken, to count short as a broken Node does. */
  short = 0
  /** A read's answer, its bytes, as Node would put them in the room (the deriver page's 5.1); none by default. */
  answer: (res: number, q: ReadQuery) => Uint8Array = () => new Uint8Array(0)
  /** Called at each call before anything else: a test sets it to refuse a call outside a server's step, as the world does. */
  guard: (call: string) => void = () => {}
  handIn(buf: Uint8Array, len: number): number {
    this.guard('handIn')
    const { own, hands, notes } = entries(buf.subarray(0, len))
    this.calls.push({ call: 'handIn', len, own, hands, notes })
    return own.length + hands.length + Math.min(notes.length, 1) - this.short
  }
  /** The own asks of every hand-in, in order. */
  own(): Own[] { return this.calls.flatMap((c) => (c.call === 'handIn' ? c.own : [])) }
  /** The runs' hand-ins of every call 1, in order. */
  hands(): Hand[] { return this.calls.flatMap((c) => (c.call === 'handIn' ? c.hands : [])) }
  /** The notes of every call 1, in order. */
  notes(): Note[] { return this.calls.flatMap((c) => (c.call === 'handIn' ? c.notes : [])) }
  /** Whether a take ends with kind 13 while takes wait, as Node's does when it leaves items behind (SHAPES 10.3); a test that scripts kind 13 itself sets it false. */
  more = true
  take(buf: Uint8Array): number {
    this.guard('take')
    this.calls.push({ call: 'take' })
    const t = this.takes.shift()
    if (t === undefined) return 0
    buf.set(t)
    if (!this.more || this.takes.length === 0) return t.length
    buf.set([MORE, 0, 0, 0, 0], t.length)
    return t.length + 5
  }
  sub(body: Uint8Array): number { this.guard('sub'); this.calls.push({ call: 'sub', body: body.slice() }); return 0 }
  health(): number { this.calls.push({ call: 'other', name: 'health' }); return 0 }
  drainTape(): number { this.calls.push({ call: 'other', name: 'drainTape' }); return 0 }
  read(res: number, q: ReadQuery, buf: Uint8Array): number {
    this.guard('read')
    this.calls.push({ call: 'read', res, q })
    const b = this.answer(res, q)
    if (b.length > buf.length) return 0
    buf.set(b)
    return b.length
  }
  listen(res: number, on: boolean, fields: FieldList | null): void { this.guard('listen'); this.calls.push({ call: 'listen', res, on, fields }) }
  open(name: string, opts: Uint8Array): number { this.guard('open'); this.calls.push({ call: 'open', name, opts: opts.slice() }); return this.#next++ }
  close(res: number): void { this.guard('close'); this.calls.push({ call: 'close', res }) }
  #points = 0
  fresh(res: number): number { this.guard('fresh'); this.calls.push({ call: 'fresh', res }); return ++this.#points }
  /** The names of the calls taken, in order. */
  names(): string[] { return this.calls.map((c) => c.call) }
}

/** Puts a world binding `bound` and a scripted line in place; gives the line and what takes them away. */
export const scripted = (bound: (name: string) => boolean = () => true, now: () => number = () => 1_700_000_000_000): { line: Script, done: () => void } => {
  install({ now, fill: seeded(1n), binds: bound })
  const line = new Script()
  installLine(line)
  return { line, done: () => { uninstallLine(); uninstall() } }
}

/** Kind 12's body: a fresh point, then 0 reached or 1 not (SHAPES 10.3). */
export const freshEnded = (point: number, reached: boolean): Uint8Array => body((w) => { w.varint(point); w.u8(reached ? 0 : 1) })

/** One take of items, each its kind and body. */
export const take = (...items: [number, Uint8Array][]): Uint8Array => {
  const w = new Writer(64)
  for (const [kind, body] of items) {
    w.u8(kind)
    w.u32(body.length)
    w.raw(body)
  }
  return w.copy()
}

const body = (fill: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  fill(w)
  return w.copy()
}

export const leadership = (group: number, gained: boolean, term: number): Uint8Array =>
  body((w) => { w.raw(ID); w.u16(group); w.u8(gained ? 1 : 0); w.varint(term) })

/** A kind 10 item's body: the number, the id, the two groups' slot runs, the row count. */
export const opened = (number: number): Uint8Array => body((w) => {
  w.varint(number); w.raw(ID); w.varint(2)
  w.u16(0); w.varint(2048); w.u16(0); w.u32(0)
  w.u16(2048); w.varint(2048); w.u16(1); w.u32(0)
  w.varint(0)
})

/** A kind 15 item's body: the open's number, then the wall time of its open (SHAPES 10.3). */
export const waits = (number: number, since: number): Uint8Array => body((w) => { w.varint(number); w.varint(since) })

/** A kind 7 item's body: the group, then `notices` as they are, read or not. */
export const notices = (group: number, bytes: readonly number[]): Uint8Array => body((w) => { w.raw(ID); w.u16(group); w.raw(Uint8Array.from(bytes)) })

/** A kind 1 item's body: the sub number, the group, then one empty batch. */
export const batch = (sub: number, group: number, base: number): Uint8Array => body((w) => {
  w.varint(sub); w.raw(ID); w.u16(group)
  putBatch(w, { resource: ID, group, term: 1, base, time: 1_700_000_000_000 }, [])
})

/** A kind 11 item's body: the sub number, then an END body. */
export const ended = (sub: number, code: number): Uint8Array => body((w) => {
  w.varint(sub)
  const e = new Writer(16)
  putEnd(e, { sub, code, where: null, earliest: null })
  // putEnd writes a whole message; the item holds its body, past the 6-byte head.
  w.raw(e.bytes().subarray(6))
})

/** A SUB message for a local reader of group 0 in log mode, from 0. */
export const subMessage = (sub: number): Uint8Array => {
  const w = new Writer(64)
  putSub(w, { sub, resource: ID, selector: WHOLE, mode: LOG, group: 0, cursor: [{ slot: 1, at: { epoch: 0, seq: 0 } }], key: null })
  return w.copy()
}

/** An answer to ask `ask`: `code`, every other field empty but those given. */
export const answer = (ask: number, code: number, more: Partial<Answer> = {}): Answer => ({
  ask, stage: 0, code, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null,
  home: hasHome(code) ? 0 : null, ...more,
})

/** A kind 9 item's body: the link, the ask number, the number in a run (0 for an own ask), then the whole ANSWER message. */
export const answerItem = (link: number, a: Answer, ask = a.ask, number = 0): Uint8Array =>
  body((w) => { w.u32(link); w.varint(ask); w.varint(number); putAnswer(w, a) })

/**
 * A kind 2 item's body: `link`, then a whole ASK of a call of `method` with `arg`, ask `ask`, on
 * `rows` and `path`, with the check naming `name` when given, else naming the resource by ID. A
 * root call, with no rows, has no numbers.
 */
export const callItem = (link: number, ask: number, method: string, arg: unknown, rows: Step[], path: Step[] = [], name: string | null = null): Uint8Array =>
  body((w) => {
    w.u32(link)
    const at = beginAsk(w, {
      ask, kind: 'call', resource: name === null ? ID : new Uint8Array(16), check: name === null ? null : { name, version: 1, incarnation: 0 },
      numbers: rows.length === 0 ? { stream: 0n, number: 0, floor: 0, before: 0 } : { stream: 5n, number: 1, floor: 0, before: 0 }, copy: 0, callId: 1, timeLeft: 10_000, stage: 0, rows, path,
    }, encodeAskCall({ method, arg }))
    putAskBody(w, encodeAskCall({ method, arg }))
    endMessage(w, at)
  })

/** Runs the microtasks queued now, and those they queue. */
export const settle = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

/** What a promise came to once the microtasks have run: its value, its error, or 'waiting'. */
export const outcome = async <T>(p: PromiseLike<T>): Promise<T | Error | 'waiting'> => {
  let out: T | Error | 'waiting' = 'waiting'
  Promise.resolve(p).then((v) => { out = v }, (e: unknown) => { out = e instanceof Error ? e : new Error(String(e)) })
  await settle()
  return out
}

/** What a test's main thread is made with, over three voters and a printer that says nothing. */
type Around = Partial<ConstructorParameters<typeof Main>[0]> & { bound?: (name: string) => boolean, now?: () => number }

/** A world, a scripted line and a main thread made with `o`, around `fn`. */
export const aroundMain = async ({ bound, now, ...o }: Around, fn: (line: Script, m: Main) => Promise<void> | void): Promise<void> => {
  const { line, done } = scripted(bound, now)
  const m = new Main({ founding: { voters: 3 }, print: () => {}, ...o })
  useMain(m)
  try {
    await fn(line, m)
  } finally {
    useMain(null)
    done()
  }
}
