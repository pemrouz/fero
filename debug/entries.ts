// What a server's main thread hands its kernel in one call 1 (SHAPES 10.2), read back from a
// recording: own asks, ends of calls on a root, the words of checks, and the notes, which say what
// each run was given by itself. As strict as Node's reader.
import { codeName } from '../client/src/codec/code.ts'
import { PLACES_MOST, type SlotAt, readSlots } from '../client/src/codec/cursor.ts'
import { Reader, Refused } from '../client/src/codec/num.ts'
import { type Step, readSteps } from '../client/src/codec/change.ts'
import { readText } from '../client/src/codec/text.ts'
import { readValue } from '../client/src/codec/value.ts'
import { NOTE } from '../server/handler/given.ts'
import type { Ending } from './questions.ts'

/** What `read` makes of bytes as they came; nothing of those the server refused too, which made no line. */
export const readable = <T>(read: () => T[]): T[] => {
  try {
    return read()
  } catch (e) {
    if (e instanceof Refused) return []
    throw e
  }
}

/** Call 1's verbs for a root call's end, a check's word and the notes. */
export const END = 0, WORD = 254, NOTES = 255

/** One entry: its local link, its verb, flags and body, and its message's bytes. */
export interface Entry { readonly link: number, readonly verb: number, readonly flags: number, readonly body: Uint8Array, readonly message: Uint8Array }

/** A hand-in's entries, one by one. */
export function* entriesOf(handIn: Uint8Array): Generator<Entry> {
  const r = new Reader(handIn)
  while (!r.done()) {
    const link = r.u32()
    const at = r.at
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    yield { link, verb, flags, body, message: handIn.subarray(at, r.at) }
  }
}

/** A root call's end: the call, how its handler ended, and where its run's own asks wrote, if named. */
export interface RootEnd extends Ending { readonly link: number, readonly ask: number, readonly places: readonly SlotAt[] | null }

/** A root call's end, every byte of it, held to each of the page's laws. */
export const readRootEnd = (b: Uint8Array): RootEnd => {
  const r = new Reader(b)
  const link = r.u32(), ask = r.varint(), code = r.u8(), value = readValue(r), placed = r.u8()
  if (code !== 0 && codeName(code) === null) throw new Error(`an end with code ${code}, which SHAPES 11.7 does not name`)
  if (placed > (code === 0 ? 1 : 0)) throw new Error(`an end of code ${code} with ${placed} for its places`)
  const places = placed === 1 ? readSlots(r, true, PLACES_MOST) : null
  if (!r.done()) throw new Error('bytes after an end')
  return { link, ask, code, value, places }
}

/** A check's word that turns a write down: its slot, its row, and why; null for one that takes all it was shown. */
export const readWord = (b: Uint8Array): { slot: number, word: { key: readonly Step[], code: number, reason: string } } | null => {
  const r = new Reader(b)
  r.varint()
  const slot = r.u16()
  r.varint()
  r.varint()
  const code = r.u8()
  return code === 0 ? null : { slot, word: { key: readSteps(r), code, reason: readText(r) } }
}

/** One note: its call, and what the run was given or how its read went. */
export type Note = { readonly link: number, readonly ask: number } & Given
/** What a run was given: a time, an id or its stream; that its read waits; or how that wait ended, and after how many of the main thread's takes and hand-ins. */
export type Given =
  | { readonly kind: 'time', readonly ms: number }
  | { readonly kind: 'id', readonly id: Uint8Array }
  | { readonly kind: 'stream', readonly stream: bigint }
  | { readonly kind: 'waits', readonly read: number }
  | { readonly kind: 'ended', readonly read: number, readonly trips: number, readonly code: number }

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
