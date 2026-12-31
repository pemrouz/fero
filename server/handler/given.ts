// What the main thread gives a run by itself (spec/METHODS.md picks 12 and 13): the clock's time, an
// id, the id of the run's own stream, and how each of its reads that waited went. No other event of
// the tape shows them, so each is written down as a note that names its run (SHAPES 10.2, "Notes").
// The notes made in a step of the main thread go down at its end, as one entry the kernel only counts; a
// replay (world/calls.ts) gives them back in the run's order.
import { idBytes } from '../../client/src/id.ts'
import { handlerNow } from '../../client/src/world.ts'
import { freshStreamId } from '../../client/src/stream.ts'
import { Writer } from '../../client/src/codec/num.ts'

/** A note's kind. */
export const NOTE = { time: 1, id: 2, stream: 3, waits: 4, ended: 5 } as const

/** What one run is given: by the main thread (`Noted`), or by a replay from the notes. */
export interface Given {
  /** The clock, in milliseconds since 1970. */
  now(): number
  /** A new id's 16 bytes. */
  id(): Uint8Array
  /** A new stream's id. */
  stream(): bigint
  /** Its read `n`, counted from 1, waits. */
  waits(n: number): void
  /** That read ended: `code` 0 by a look at the copy, else what ended it. */
  ended(n: number, code: number): void
}

/** The step's notes, not handed in yet, and how many takes and hand-ins it has made. */
export class Notes {
  readonly w = new Writer(0)
  trips = 0
}

/** What the main thread gives the run of call `ask` on `link`, each noted. */
export class Noted implements Given {
  readonly #notes: Notes
  readonly #link: number
  readonly #ask: number

  constructor(notes: Notes, link: number, ask: number) {
    this.#notes = notes
    this.#link = link
    this.#ask = ask
  }

  #note(kind: number): Writer {
    const { w } = this.#notes
    w.varint(this.#link)
    w.varint(this.#ask)
    w.u8(kind)
    return w
  }

  now(): number {
    const ms = handlerNow()
    this.#note(NOTE.time).varint(ms)
    return ms
  }

  id(): Uint8Array {
    const id = idBytes()
    this.#note(NOTE.id).raw(id)
    return id
  }

  stream(): bigint {
    const id = freshStreamId()
    this.#note(NOTE.stream).u64(id)
    return id
  }

  waits(n: number): void { this.#note(NOTE.waits).varint(n) }

  ended(n: number, code: number): void {
    const w = this.#note(NOTE.ended)
    w.varint(n)
    w.varint(this.#notes.trips)
    w.u8(code)
  }
}
