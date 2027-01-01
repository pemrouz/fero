// Call 1's entries read back (SHAPES 10.1, 10.2), for tests and the world alone: own asks, root
// calls' ends, the words of checks and the notes, each read as strictly as Node's reader reads it. No product file reads
// one.
import { NOTES, type Note, WORD, readNotes, readRootEnd as read } from '../../debug/entries.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { type Ask, readAsk } from '../../client/src/codec/ask.ts'
import { RULE, RULE_THREW } from '../../client/src/codec/code.ts'
import { readText } from '../../client/src/codec/text.ts'
import { readSteps } from '../../client/src/codec/change.ts'
import { type DropAsk, readDropAsk } from '../../client/test/server-half.ts'

/** One own ask of a call 1: its local link, its message's verb and flags, and its ASK read. */
export interface Own { link: number, verb: number, flags: number, ask: Ask }

/** A root call's end (SHAPES 10.2), read: the call, how its handler ended, and where its run's own asks wrote, if named. */
export interface RootEnd {
  link: number
  ask: number
  outcome: { kind: 'ended', value: unknown } | { kind: 'refused', code: number, reason: unknown }
  places: readonly SlotAt[] | null
}

/** One end's bytes, read strictly (debug/entries.ts). */
export const readRootEnd = (b: Uint8Array): RootEnd => {
  const { link, ask, code, value, places } = read(b)
  return { link, ask, outcome: code === 0 ? { kind: 'ended', value } : { kind: 'refused', code, reason: value }, places }
}

/** A check's word (SHAPES 10.2), read: the look it answers, how many of its writes it takes, and the refusal of the next. */
export interface Word { readonly number: number, readonly slot: number, readonly look: number, readonly taken: number, readonly no: readonly [number, string] | null, readonly row: readonly unknown[] | null }

const readWord = (b: Uint8Array): Word => {
  const r = new Reader(b)
  const number = r.varint(), slot = r.u16(), look = r.varint(), taken = r.varint(), code = r.u8()
  if (code !== 0 && code !== RULE && code !== RULE_THREW) throw new Error(`a word that refuses by code ${code}`)
  const row = code === 0 ? null : readSteps(r), no = code === 0 ? null : [code, readText(r)] as const
  if (row?.length === 0) throw new Error('a word that refuses no row')
  if (!r.done()) throw new Error('bytes after a word')
  return { number, slot, look, taken, no, row }
}

/** A call 1's entries, read strictly as Node reads them: each a local link, then a whole message, a root call's end, a check's word or, last, the notes. An own ask that removes a table is one of `drops`. */
export const entries = (b: Uint8Array): { own: Own[], drops: DropAsk[], ends: RootEnd[], words: Word[], notes: Note[] } => {
  const own: Own[] = []
  const drops: DropAsk[] = []
  const ends: RootEnd[] = []
  const words: Word[] = []
  const notes: Note[] = []
  const r = new Reader(b)
  while (!r.done()) {
    const link = r.u32()
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    if (verb === 0 || verb === WORD || verb === NOTES) {
      if (flags !== 0) throw new Error(`an entry with flags ${flags}`)
      if (verb === 0) ends.push(readRootEnd(body))
      else if (verb === WORD) words.push(readWord(body))
      else if (!r.done()) throw new Error('an entry after the notes')
      else notes.push(...readNotes(body))
    } else {
      const drop = readDropAsk(body)
      if (drop !== null) drops.push(drop)
      else own.push({ link, verb, flags, ask: readAsk(flags, body) })
    }
  }
  return { own, drops, ends, words, notes }
}
