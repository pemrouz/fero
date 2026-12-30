// What a life's main thread gave its runs by itself, read back for the replay of a call (calls.ts;
// spec/METHODS.md pick 13): the notes its hand-ins carried (SHAPES 10.2), and the rows its call 6
// gave. A replayed run asks for each in the order its run did, and is given what the run was.
//
// A place on a life's tape is counted in trips, its takes and its hand-ins, as the notes count
// them, and a row's bytes in its takes: call 6 reads as of the last take.
//
// Past the life's last hand-in no note is known, since notes ride hand-ins, and none is needed: a
// run made nothing after it, or a hand-in would have carried that. So there a read waits for ever,
// and a time or an id is nothing.
import { Copy, type Seams } from '../server/handler/reads.ts'
import { Room } from '../server/rows.ts'
import { type Given } from '../server/handler/given.ts'
import { readInput } from '../server/calls.ts'
import { NOTES, type Note, readNotes } from '../server/test/notes.ts'
import { Reader } from '../client/src/codec/num.ts'
import { type LineRecord, TAPE, entriesOf } from './tape.ts'

/** A note without its call. */
type Kind = Note['kind']
type Ended = Extract<Note, { kind: 'ended' }>

/** A call's key: its link and its ask number. */
const keyOf = (link: number, ask: number): string => `${link}:${ask}`

/** Call 6's question, its room left out: a read that found its room too small asks the same again. */
const questionOf = (body: Uint8Array): string => {
  const r = new Reader(body)
  const res = r.varint()
  r.varint()
  return `${res}/${Buffer.from(body.subarray(r.at)).toString('hex')}`
}

/** What a life's main thread gave its runs, and where the walk of its tape stands. */
export class LifeGiven {
  /** Each call's notes, in the order made. */
  readonly #notes = new Map<string, Note[]>()
  /** The ends of the life's reads that waited, in order, and how many the walk has given. */
  readonly #ends: Ended[] = []
  #given = 0
  /** What each question gave, by the takes made before it. */
  readonly #rows = new Map<string, Uint8Array>()
  /** The trips made once the life's last hand-in was. */
  #last = 0
  trips = 0
  takes = 0

  /** The life's line calls, each with its record of the line view. */
  constructor(calls: Iterable<{ kind: number, body: Uint8Array, rec: LineRecord }>) {
    let trips = 0, takes = 0
    for (const { kind, body, rec } of calls) {
      if (kind === TAPE.take) { trips++; takes++ }
      if (kind === TAPE.read && rec.line > 0) this.#rows.set(`${takes}/${questionOf(body)}`, rec.bytes as Uint8Array)
      if (kind !== TAPE.handIn) continue
      this.#last = ++trips
      for (const x of entriesOf(body)) {
        if (x.verb !== NOTES) continue
        for (const n of readNotes(x.body)) {
          const k = keyOf(n.link, n.ask)
          const to = this.#notes.get(k)
          if (to === undefined) this.#notes.set(k, [n])
          else to.push(n)
          if (n.kind === 'ended') this.#ends.push(n)
        }
      }
    }
  }

  /** Whether the walk is past the life's last hand-in, where no note is known. */
  get past(): boolean { return this.trips >= this.#last }

  /** The calls some note names, each as `link:ask`. */
  get named(): Iterable<string> { return this.#notes.keys() }

  notes(link: number, ask: number): readonly Note[] { return this.#notes.get(keyOf(link, ask)) ?? [] }

  /** What `question` gave after the last take, or undefined: the life never asked it there. */
  rows(question: string): Uint8Array | undefined { return this.#rows.get(`${this.takes}/${question}`) }

  /**
   * The reads that ended here: by a look at the copy, once a turn's takes are in; or by their
   * time, at a step's start, before its takes.
   */
  *ends(by: 'look' | 'time'): Generator<Ended> {
    for (;;) {
      const n = this.#ends[this.#given]
      if (n === undefined || n.trips > this.trips || (n.code === 0) !== (by === 'look')) return
      this.#given++
      yield n
    }
  }
}

/** What one replayed run is given, and its reads. `differ` is told what it asked that its run did not. */
export class RunGiven implements Given {
  readonly #life: LifeGiven
  readonly #notes: readonly Note[]
  readonly #differ: (what: string) => void
  #at = 0
  /** The reads that wait here, by their number: what looks again, and what ends one whose time ran out. */
  readonly #waiting = new Map<number, { look: () => void, late: (() => void) | null }>()
  /** The timer of the read being made to wait. */
  #late: (() => void) | null = null
  #copy: Copy | null

  /** For a run of resource `number`, `name`, whose slots `groupOf` places. */
  constructor(life: LifeGiven, notes: readonly Note[], number: number, name: string, groupOf: Seams['groupOf'], differ: (what: string) => void) {
    this.#life = life
    this.#notes = notes
    this.#differ = differ
    this.#copy = new Copy({
      name, groupOf,
      room: new Room(name, (q, buf) => {
        const got = life.rows(questionOf(readInput(number, q, 0)))
        if (got === undefined) {
          differ('a read of its rows its run did not make there')
          throw new Error('a read the run did not make')
        }
        if (got.length > buf.length) return 0
        buf.set(got)
        return got.length
      }),
      seen: () => null,
      point: () => { throw new Error('a replayed read asks no point') },
      after: (_ms, fire) => {
        this.#late = fire
        return () => {}
      },
      replay: {
        waited: (n) => life.past || notes.some((x) => x.kind === 'waits' && x.read === n),
        waits: (n, look) => {
          this.#waiting.set(n, { look, late: this.#late })
          this.#late = null
        },
      },
    })
  }

  copy(): Copy | null { return this.#copy }

  /** Its resource closed. */
  close(): void {
    this.#copy?.close()
    this.#copy = null
  }

  /** Its run's next note, which is of `kind`; null past the life's last hand-in, or where they part. */
  #next<K extends Kind>(kind: K, what: string): Extract<Note, { kind: K }> | null {
    const n = this.#notes[this.#at]
    if (n?.kind === kind) {
      this.#at++
      return n as Extract<Note, { kind: K }>
    }
    if (n !== undefined || !this.#life.past) this.#differ(`${what}, where its run's next note is ${n?.kind ?? 'none'}`)
    return null
  }

  now(): number { return this.#next('time', 'it asks the time')?.ms ?? 0 }
  id(): Uint8Array { return this.#next('id', 'it asks an id')?.id ?? new Uint8Array(16) }
  stream(): bigint { return this.#next('stream', 'it makes its stream')?.stream ?? 0n }

  waits(n: number): void {
    const x = this.#next('waits', `its read ${n} waits`)
    if (x !== null && x.read !== n) this.#differ(`its read ${n} waits, where its run's read ${x.read} did`)
  }

  ended(n: number, code: number): void {
    const x = this.#next('ended', `its read ${n} ends`)
    if (x !== null && (x.read !== n || x.code !== code)) this.#differ(`its read ${n} ends with ${code}, where its run's read ${x.read} did with ${x.code}`)
  }

  /** Its read ended here, as `n` says. */
  end(n: Ended): void {
    const w = this.#waiting.get(n.read)
    this.#waiting.delete(n.read)
    const end = n.code === 0 ? w?.look : w?.late
    if (end === undefined || end === null) this.#differ(`its read ${n.read} does not wait, where its run's ended`)
    else end()
  }

  /** What its run was given that it never asked for, or null. */
  left(): string | null {
    const n = this.#notes[this.#at]
    return n === undefined ? null : `its run was given more: its next note is ${n.kind}`
  }
}
