// Call 1's entries read back (SHAPES 10.2), for tests and the world alone: own asks, runs'
// hand-ins and the notes, each read as strictly as Node's reader reads it. No product file reads
// one.
import { NOTES, type Note, readNotes } from './notes.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { PLACES_MOST, type SlotAt, readSlots } from '../../client/src/codec/cursor.ts'
import { type Ask, type AskWrite, readAsk, readAskWrite } from '../../client/src/codec/ask.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { THREW, codeName } from '../../client/src/codec/code.ts'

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
  /** Field 8: where the run wrote by asks of its own, null with bit 6 clear. */
  places: SlotAt[] | null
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
  // Bit 6: the places follow an end's value, and only an end's (field 8).
  const placed = (byte & 0x40) !== 0
  const o = byte & 0x3f
  if (placed && o !== 1) throw new Error(`places with outcome ${o}`)
  const outcome: Hand['outcome'] = o === 0 ? { kind: 'goes' }
    : o === 1 ? { kind: 'ended', value: readValue(r) }
    : o === 2 ? { kind: 'refused', code: r.u8(), reason: readValue(r) }
    : (() => { throw new Error(`a hand-in of outcome ${o}`) })()
  if (outcome.kind === 'refused' && codeName(outcome.code) === null) throw new Error(`a hand-in refused with code ${outcome.code}, which SHAPES 11.7 does not name`)
  const places = placed ? readSlots(r, true, PLACES_MOST) : null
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
  return { resource, group, link, ask, outcome, whole, places, changes }
}

/** A call 1's entries, read strictly as Node reads them: each a local link, then a whole message, a hand-in or, last, the notes. */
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
      else if (!r.done()) throw new Error('an entry after the notes')
      else notes.push(...readNotes(body))
    } else {
      own.push({ link, verb, flags, ask: readAsk(flags, body) })
    }
  }
  return { own, hands, notes }
}
