// The notes' entry read back (SHAPES 10.2, "Notes"), for tests and the world alone: what the main
// thread gave its runs by itself, as server/handler/given.ts writes it. No product file reads one.
import { NOTE } from '../handler/given.ts'
import { Reader } from '../../client/src/codec/num.ts'

/** Call 1's verb for the notes. */
export const NOTES = 255

/** One note: its call, and what the run was given or how its read went. */
export type Note = { readonly link: number, readonly ask: number } & (
  | { readonly kind: 'time', readonly ms: number }
  | { readonly kind: 'id', readonly id: Uint8Array }
  | { readonly kind: 'stream', readonly stream: bigint }
  | { readonly kind: 'waits', readonly read: number }
  | { readonly kind: 'ended', readonly read: number, readonly trips: number, readonly code: number })

/** The notes of an entry's body, in the order they were made. */
export const readNotes = (body: Uint8Array): Note[] => {
  const r = new Reader(body)
  const out: Note[] = []
  while (!r.done()) {
    const call = { link: r.varint(), ask: r.varint() }
    const kind = r.u8()
    switch (kind) {
      case NOTE.time: out.push({ ...call, kind: 'time', ms: r.varint() }); break
      case NOTE.id: out.push({ ...call, kind: 'id', id: r.take(16).slice() }); break
      case NOTE.stream: out.push({ ...call, kind: 'stream', stream: r.u64() }); break
      case NOTE.waits: out.push({ ...call, kind: 'waits', read: r.varint() }); break
      case NOTE.ended: out.push({ ...call, kind: 'ended', read: r.varint(), trips: r.varint(), code: r.u8() }); break
      default: throw new Error(`a note of kind ${kind}`)
    }
  }
  if (out.length === 0) throw new Error('an entry of no note')
  return out
}
