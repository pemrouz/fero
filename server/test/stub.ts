// A scripted line for the main thread's tables (server/DESIGN.md 5.3, J-turn and J-open): it
// keeps every call, gives each open the next resource number, and gives the takes queued for
// it, then 0. Items are made by hand, in SHAPES 10.3's bytes. Since S5a a hand-in is read as
// Node reads it, own asks each a local link and a whole ASK, and gives their count.
import { installLine, uninstallLine, type FieldList, type Line, type ReadQuery } from '../line.ts'
import { install, seeded, uninstall } from '../../client/src/world.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putBatch } from '../../client/src/codec/batch.ts'
import { putEnd, putSub, LOG, WHOLE } from '../../client/src/codec/flow.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { type Ask, readAsk } from '../../client/src/codec/ask.ts'
import { type Answer, putAnswer } from '../../client/src/codec/answer.ts'

/** One call the line took: its name and what it was given. */
export type Call =
  | { call: 'take' } | { call: 'handIn', len: number, own: Own[] } | { call: 'sub', body: Uint8Array }
  | { call: 'open', name: string, opts: Uint8Array } | { call: 'close', res: number }
  | { call: 'read', res: number, q: ReadQuery } | { call: 'listen', res: number, on: boolean, fields: FieldList | null }
  | { call: 'other', name: string }

export const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)

/** One own ask of a hand-in: its local link, its message's verb and flags, and its ASK read. */
export interface Own { link: number, verb: number, flags: number, ask: Ask }

/** A hand-in's own asks, read strictly as Node reads them: each a local link, then a whole message. */
export const ownAsks = (b: Uint8Array): Own[] => {
  const out: Own[] = []
  const r = new Reader(b)
  while (!r.done()) {
    const link = r.u32()
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    out.push({ link, verb, flags, ask: readAsk(flags, body) })
  }
  return out
}

export class Script implements Line {
  readonly calls: Call[] = []
  readonly takes: Uint8Array[] = []
  #next = 1
  /** How many asks of each hand-in the line leaves untaken, to count short as a broken Node does. */
  short = 0
  /** A read's answer, its bytes, as Node would put them in the room (the deriver page's 6.4, R4a); none by default. */
  answer: (res: number, q: ReadQuery) => Uint8Array = () => new Uint8Array(0)
  /** Called at each call before anything else: a test sets it to refuse a call outside a server's step, as the world does. */
  guard: (call: string) => void = () => {}
  handIn(buf: Uint8Array, len: number): number {
    this.guard('handIn')
    const own = ownAsks(buf.subarray(0, len))
    this.calls.push({ call: 'handIn', len, own })
    return own.length - this.short
  }
  /** The own asks of every hand-in, in order. */
  own(): Own[] { return this.calls.flatMap((c) => (c.call === 'handIn' ? c.own : [])) }
  take(buf: Uint8Array): number {
    this.guard('take')
    this.calls.push({ call: 'take' })
    const t = this.takes.shift()
    if (t === undefined) return 0
    buf.set(t)
    return t.length
  }
  sub(body: Uint8Array): number { this.guard('sub'); this.calls.push({ call: 'sub', body: body.slice() }); return 0 }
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
  ask, stage: 0, code, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null, ...more,
})

/** A kind 9 item's body: the local link, the ask number, then the whole ANSWER message. */
export const answerItem = (link: number, a: Answer, ask = a.ask): Uint8Array => body((w) => { w.u32(link); w.varint(ask); putAnswer(w, a) })

/** Runs the microtasks queued now, and those they queue. */
export const settle = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })
