// A scripted line for the main thread's tables (server/DESIGN.md 5.3, J-turn and J-open): it
// keeps every call, gives each open the next resource number, and gives the takes queued for
// it, then 0. Items are made by hand, in SHAPES 10.3's bytes.
import { installLine, uninstallLine, type Line } from '../line.ts'
import { install, seeded, uninstall } from '../../client/src/world.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putBatch } from '../../client/src/codec/batch.ts'
import { putEnd, putSub, LOG, WHOLE } from '../../client/src/codec/flow.ts'

/** One call the line took: its name and what it was given. */
export type Call =
  | { call: 'take' } | { call: 'handIn', len: number } | { call: 'sub', body: Uint8Array }
  | { call: 'open', name: string, opts: Uint8Array } | { call: 'close', res: number }
  | { call: 'other', name: string }

export const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)

export class Script implements Line {
  readonly calls: Call[] = []
  readonly takes: Uint8Array[] = []
  #next = 1
  handIn(_buf: Uint8Array, len: number): number { this.calls.push({ call: 'handIn', len }); return 1 }
  take(buf: Uint8Array): number {
    this.calls.push({ call: 'take' })
    const t = this.takes.shift()
    if (t === undefined) return 0
    buf.set(t)
    return t.length
  }
  sub(body: Uint8Array): number { this.calls.push({ call: 'sub', body: body.slice() }); return 0 }
  drainTape(): number { this.calls.push({ call: 'other', name: 'drainTape' }); return 0 }
  read(): number { this.calls.push({ call: 'other', name: 'read' }); return 0 }
  listen(): void { this.calls.push({ call: 'other', name: 'listen' }) }
  open(name: string, opts: Uint8Array): number { this.calls.push({ call: 'open', name, opts: opts.slice() }); return this.#next++ }
  close(res: number): void { this.calls.push({ call: 'close', res }) }
  /** The names of the calls taken, in order. */
  names(): string[] { return this.calls.map((c) => c.call) }
}

/** Puts a world binding `bound` and a scripted line in place; gives the line and what takes them away. */
export const scripted = (bound: (name: string) => boolean = () => true): { line: Script, done: () => void } => {
  install({ now: () => 1_700_000_000_000, fill: seeded(1n), binds: bound })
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

/** Runs the microtasks queued now, and those they queue. */
export const settle = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })
