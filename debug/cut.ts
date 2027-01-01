// Each method call of a server's life cut out of what its main thread handed its kernel and was
// given back (debug/DESIGN.md 2.4): what the call was asked, then step by step what it was told and
// what it did. Both are on a real server's recording (front.ts), and a replay of a life's kernel
// gives the second again (spec/RECORDER.md 2.7). A call so cut runs again alone (play.ts).
import { type Answer, type CheckAnswer, GROUPED, NO_LEADER_HINT, ROWS, STREAM } from '../client/src/codec/answer.ts'
import { type Ask, readAsk } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import { ASK, VERSION } from '../client/src/codec/frame.ts'
import { Reader, sameBytes } from '../client/src/codec/num.ts'
import { SLOTS } from '../client/src/codec/slot.ts'
import { readText } from '../client/src/codec/text.ts'
import type { Rows } from '../client/src/shape.ts'
import { ANSWERS, CALL, type Item, MORE, OPENED, readItem } from '../server/items.ts'
import { KIND, readInput } from '../server/calls.ts'
import type { ReadQuery } from '../server/line.ts'
import { END, type Given, NOTES, type Note, type RootEnd, entriesOf, readNotes, readRootEnd, readable } from './entries.ts'
import { type Question, type Said, questionsOf, readSaid } from './questions.ts'

/** One call of the line: its kind, its input, and what it gave: a number, and the bytes a take, a read and a round of questions fill, null where the recording had no room for them. */
export interface LineCall {
  readonly kind: number
  readonly body: Uint8Array
  readonly gave: number
  readonly bytes: Uint8Array | null
  /** The clock then, by the kernel's last tick, in ms; and where it is on the recording. */
  readonly time: number
  readonly input: number
  readonly event: number
}

/** What a call was told: of its question; the answer to this copy of its own ask of that call id; what its server's client now knows of the resource; or how its read that waited ended, 0 for a look at the copy. */
export type Told =
  | { readonly kind: 'said', readonly said: Said }
  | { readonly kind: 'answer', readonly to: number, readonly copy: number, readonly answer: Answer }
  | { readonly kind: 'learned', readonly check: CheckAnswer }
  | { readonly kind: 'ended', readonly read: number, readonly code: number }

/** What a call did: a question, on a row; on the root each copy of an ask of its own, and its end. */
export type Did =
  | { readonly kind: 'question', readonly question: Question }
  | { readonly kind: 'ask', readonly ask: Ask }
  | { readonly kind: 'end', readonly end: RootEnd }

/** One step of a call: what reached it together, and what it then did. */
export interface Turn {
  readonly time: number
  readonly told: Told[]
  readonly did: Did[]
  /** How many takes its server had made when the first of `told` came, and when all had. */
  readonly from: number
  takes: number
  readonly input: number
  readonly event: number
}

/** One call. */
export interface Call {
  /** The link it came up with, and its number there. */
  readonly link: number
  readonly ask: number
  /** The resource, and how its rows are named. */
  readonly table: string
  readonly rows: Rows
  readonly method: string
  readonly arg: unknown
  /** The row's steps it was called on, none for the root, and the path below them. */
  readonly on: readonly Step[]
  readonly path: readonly Step[]
  /** The times, the ids and the stream it was given, and which of its reads waited, in order. */
  readonly given: Given[]
  readonly turns: Turn[]
  /** What its server's client knew of the resource before the first ask of its own, which waits for that; null for nothing yet, and where it made none. */
  learned: CheckAnswer | null
  /** How long its server's client waited for an answer before it sent a write of its again, in ms; null where it made none. */
  span: number | null
  /** Whether it has its handler's own acts alone (`plain`, saved.ts), without what its client added to send them. */
  readonly plain: boolean
}

/** A call as its life has it, with what its server's handlers read. */
export interface Cut extends Call { readonly read: Reads }
/**
 * The bytes call 6 gave for `q` once `from` takes were in and `to` at most, and how many were: the
 * first there are, and undefined where no handler asked it then. Whose read it was is not recorded.
 */
export type Reads = (from: number, to: number, q: ReadQuery) => { readonly takes: number, readonly bytes: Uint8Array } | undefined

/** A read's resource, by its number, and its question. Its room is left out: one that found it too small asks the same again. */
const readOf = (body: Uint8Array): { resource: number, question: string } => {
  const r = new Reader(body), resource = r.varint()
  r.varint()
  return { resource, question: Buffer.from(body.subarray(r.at)).toString('hex') }
}

/** What call 8 does, its first byte: an open, a close of a table that was removed, else a close. */
const OPEN = 1, REMOVED = 3

const callKey = (link: number, ask: number): string => `${link}:${ask}`

/** A stream and an id that stand for any other. */
export const SOME_STREAM = 1n
export const SOME_ID = new Uint8Array(16)

/** An own ask but for its number on the line and its resource, its server's client's both: a handler asks of none but the call's. */
export const bare = (a: Ask): Ask => ({ ...a, ask: 0, check: null, resource: SOME_ID })

/** An own ask as its handler made it: what its client added to send it, its numbers and its time, is no act of the handler's, and another fero may choose others. */
export const plainAsk = (a: Ask): Ask => ({ ...bare(a), numbers: { stream: SOME_STREAM, number: 0, floor: 0, before: 0 }, copy: 0, timeLeft: 0 })

/** A run's end, without where its own asks wrote, which its server adds. */
export const plainEnd = (e: RootEnd): RootEnd => ({ ...e, places: null })

/** Whether a call's end is in the turn. */
export const endsIn = (t: Turn): boolean => t.did.some((d) => d.kind === 'end' || d.kind === 'question' && d.question.end !== null)
/** Whether a call ended in its server's life. */
export const hasEnd = (c: Call): boolean => c.turns.some(endsIn)

/** A resource of the life, by its name; its id once its open is done. */
interface Res { readonly name: string, readonly number: number, rows: Rows, id: Uint8Array | null }

/** A server's address in a call's answers: a call's own client has the line alone, so a saved call names none. */
export const SOMEWHERE = '-'
export const NOBODY = { peer: 0n, id: SOME_ID, address: SOMEWHERE }
/** A resource's check without its servers and its project. */
const serverless = (c: CheckAnswer): CheckAnswer => ({ ...c, resource: SOME_ID, groups: c.groups.map((g) => ({ ...g, members: [NOBODY], leader: NO_LEADER_HINT })) })

/** What a client knew of a resource where the recording's first files have gone, and what a saved call says it did: one group, led by nobody it knows. */
export const someCheck = (rows: Rows): CheckAnswer => ({
  resource: SOME_ID, version: VERSION, incarnation: 1, layout: [{ first: 0, len: SLOTS, group: 0 }],
  groups: [{ number: 0, incarnation: 1, members: [NOBODY], leader: NO_LEADER_HINT }], shape: rows === true ? ROWS : rows === false ? STREAM : GROUPED,
})

/** Bit 7 of an item's kind: a recording has its head alone, since the disk holds its bytes (SHAPES 10.4). */
const ALONE = 1 << 7

/** The items a take gave; of one `kind`, where it is named. */
export function* itemsOf(c: LineCall, of: number | null = null): Generator<Item> {
  if (c.kind !== KIND.take || c.bytes === null) return
  for (const r = new Reader(c.bytes, 0, c.bytes.length); !r.done();) {
    const at = r.at, kind = r.u8(), len = r.u32()
    if ((kind & ALONE) !== 0) continue
    const body = r.take(len)
    if (of === null || of === kind) yield readItem(kind, body, at)
  }
}

/** What a server's main thread knows at a place in its life: its resources, what its client learned of each, and how often it crossed the line. */
export class Knows {
  takes = 0
  /** Its takes and its hand-ins. */
  trips = 0
  readonly #open = new Map<number, Res>()
  readonly #closed: Res[] = []
  readonly learned = new Map<string, CheckAnswer>()
  /** Its own asks, by their numbers on the line: null for one that removes a table, which no call makes. */
  readonly asks = new Map<number, Ask | null>()

  /** The newest open resource that is so, or the newest closed one. */
  named(is: (r: Res) => boolean, open = true): Res | undefined { return (open ? [...this.#open.values()] : this.#closed).findLast(is) }

  /** An open or a close. */
  opens(c: LineCall): void {
    const r = new Reader(c.body), what = r.u8()
    if (what === OPEN) this.#open.set(c.gave, { name: readText(r), number: c.gave, rows: true, id: null })
    else {
      const number = r.varint(), res = this.#open.get(number)
      this.#open.delete(number)
      if (res !== undefined) this.#closed.push(res)
      // The name's next table is another.
      if (what === REMOVED) this.learned.delete(res?.name ?? '')
    }
  }

  opened(it: Extract<Item, { kind: typeof OPENED }>): void { Object.assign(this.#open.get(it.number) as Res, { id: it.id.slice(), rows: it.holds }) }

  /** What an own ask's answer taught its client of a resource, the first time one does: its name, and what it is. */
  learns(ask: number, { check }: Answer): { name: string, check: CheckAnswer } | null {
    const name = check === null ? undefined : this.named((x) => x.id !== null && sameBytes(x.id, check.resource))?.name ?? this.asks.get(ask)?.check?.name
    if (name === undefined || this.learned.has(name)) return null
    const known = serverless(check as CheckAnswer)
    this.learned.set(name, known)
    return { name, check: known }
  }

  /** A call of the line before those whose calls are cut. */
  pass(c: LineCall): void {
    if (c.kind === KIND.open) this.opens(c)
    if (c.kind === KIND.take) this.takes++
    if (c.kind === KIND.take || c.kind === KIND.handIn) this.trips++
    for (const it of itemsOf(c)) {
      if (it.kind === OPENED) this.opened(it)
      if (it.kind === ANSWERS) this.learns(it.ask, it.said)
    }
    for (const x of c.kind === KIND.handIn ? entriesOf(c.body) : []) if (x.verb === ASK) this.asked(x)
  }

  /** An own ask handed in, but for one that removes a table. */
  asked({ flags, body }: { flags: number, body: Uint8Array }): Ask[] {
    const asks = readable(() => [readAsk(flags, body)])
    this.asks.set(new Reader(body).varint(), asks[0] ?? null)
    return asks
  }
}

/**
 * The calls of one server life, in the order they came up, from its line calls in theirs. With
 * `before`, those that came up in the stretch `line` is, past what that passed; then what an
 * earlier call is told or does there is passed over, which in a whole life is a fault.
 */
export const cut = (line: readonly LineCall[], before: Knows | null = null): Cut[] => {
  const calls: Cut[] = [], byCall = new Map<string, Cut>(), byStream = new Map<bigint, Cut>()
  const knows = before ?? new Knows(), { learned, asks: out } = knows
  const strange = (what: string): void => { if (before === null) throw new Error(what) }
  // A hand-in's notes are of the step it ends, so they are known before the walk.
  const notes = new Map<string, Given[]>(), ends: Extract<Note, { kind: 'ended' }>[] = []
  const answers = new Map<string, { takes: number, bytes: Uint8Array }[]>()
  let n = knows.takes
  for (const c of line) {
    if (c.kind === KIND.take) n++
    if (c.kind === KIND.read && c.gave > 0 && c.bytes !== null) {
      const { resource, question } = readOf(c.body), key = `${resource}/${question}`, of = answers.get(key) ?? []
      if (of.at(-1)?.takes !== n) of.push({ takes: n, bytes: c.bytes })
      answers.set(key, of)
    }
    if (c.kind !== KIND.handIn) continue
    for (const x of entriesOf(c.body)) {
      if (x.verb === NOTES) for (const { link, ask, ...given } of readNotes(x.body)) {
        const key = callKey(link, ask), of = notes.get(key)
        if (of === undefined) notes.set(key, [given])
        else of.push(given)
        if (given.kind === 'ended') ends.push({ link, ask, ...given })
      }
    }
  }
  /** The main thread's step: 0 between two; whether its takes still come; and its clock. */
  let step = 0, taking = false, open = false, now = 0
  let at = line[0] as LineCall
  const stepOf = new Map<Turn, number>()
  /** The call's turn in this step, made where it has none. */
  const turnOf = (c: Call): Turn => {
    const last = c.turns.at(-1)
    if (last !== undefined && stepOf.get(last) === step) return last
    const t: Turn = { time: at.time, told: [], did: [], from: knows.takes, takes: knows.takes, input: at.input, event: at.event }
    stepOf.set(t, step)
    c.turns.push(t)
    return t
  }
  const tell = (c: Call, told: Told): void => { turnOf(c).told.push(told) }
  /** The reads that ended here: by a look once a step's takes are in, by time as it begins. */
  const ended = (looked: boolean): void => {
    for (let n = ends[0]; n !== undefined && n.trips <= knows.trips && (n.code === 0) === looked; n = ends[0]) {
      ends.shift()
      const c = byCall.get(callKey(n.link, n.ask))
      if (c === undefined) strange(`a note of call ${n.ask} on link ${n.link}, a call the life never ran`)
      else tell(c, { kind: 'ended', read: n.read, code: n.code })
    }
  }
  const begin = (): void => {
    step++
    open = true
    now = at.time
  }

  const answered = ({ ask, said }: { ask: number, said: Answer }): void => {
    const a = out.get(ask)
    if (a === null) return
    const learnt = knows.learns(ask, said)
    if (learnt !== null) for (const c of calls) if (c.on.length === 0 && c.table === learnt.name && c.turns.at(-1)?.did.at(-1)?.kind !== 'end') tell(c, { kind: 'learned', check: learnt.check })
    if (a === undefined) return strange(`an answer to own ask ${ask}, which no hand-in of the life sent`)
    const call = byStream.get(a.numbers.stream)
    if (call !== undefined) tell(call, { kind: 'answer', to: a.callId, copy: a.copy, answer: { ...said, ask: 0, check: null, where: said.where && SOMEWHERE } })
  }
  const sent = (a: Ask): void => {
    if (a.kind === 'hint') return
    const call = byStream.get(a.numbers.stream)
    if (call === undefined) return
    if (call.learned === null && !call.turns.some((t) => t.told.some((x) => x.kind === 'learned'))) {
      // One that names its resource by its id alone knew it, though the answer that taught it may be from before the recording's files.
      if (a.check === null && !learned.has(call.table)) learned.set(call.table, someCheck(call.rows))
      call.learned = learned.get(call.table) ?? null
    }
    turnOf(call).did.push({ kind: 'ask', ask: bare(a) })
    if (a.kind !== 'call') call.span = a.timeLeft
  }
  const called = ({ link, ask }: { link: number, ask: Ask }): void => {
    const { call } = ask
    if (call === null) throw new Error(`call ${ask.ask} carries no method`)
    const is = (x: Res): boolean => (ask.check !== null ? x.name === ask.check.name : x.id !== null && sameBytes(x.id, ask.resource))
    const r = knows.named(is)
    if (r === undefined || r.id === null) {
      // Its resource closed before it came up: it is answered without its handler.
      if (knows.named(is, false) !== undefined) return
      return strange(`call ${ask.ask} on link ${link} to a resource the life has not opened`)
    }
    const key = callKey(link, ask.ask)
    if (byCall.has(key)) throw new Error(`call ${ask.ask} on link ${link} came up twice`)
    const c: Cut = {
      link, ask: ask.ask, table: r.name, rows: r.rows, method: call.method, arg: call.arg, on: ask.rows, path: ask.path,
      given: notes.get(key) ?? [], turns: [], learned: null, span: null, plain: false,
      read: (from, to, q) => answers.get(`${r.number}/${readOf(readInput(r.number, q, 0)).question}`)?.find((x) => x.takes >= from && x.takes <= to),
    }
    byCall.set(key, c)
    calls.push(c)
    turnOf(c)
    for (const n of c.given) if (n.kind === 'stream') byStream.set(n.stream, c)
  }

  const took = (c: LineCall): void => {
    knows.takes++
    knows.trips++
    let more = false
    for (const it of itemsOf(c)) {
      if (it.kind === MORE) more = true
      else if (it.kind === CALL) called(it)
      else if (it.kind === ANSWERS) answered(it)
      else if (it.kind === OPENED) knows.opened(it)
    }
    if (more || !taking) return
    taking = false
    ended(true)
    for (const x of calls) if (stepOf.get(x.turns.at(-1) as Turn) === step) (x.turns.at(-1) as Turn).takes = knows.takes
  }
  const asked = (c: LineCall): void => {
    if (c.bytes === null) return strange('what was said to a step is not there')
    const questions = questionsOf(new Reader(c.body)), said = readSaid(c.bytes, questions)
    for (let i = 0; i < questions.length;) {
      const { link, ask } = questions[i] as Question, from = i
      // The two that read its rows for the resource's check go down together, one behind the other.
      while (questions[i]?.link === link && questions[i]?.ask === ask) i++
      const call = byCall.get(callKey(link, ask))
      if (call === undefined) {
        strange(`a question of call ${ask} on link ${link}, no call the life took`)
        continue
      }
      const told = said.slice(from, i).map((said): Told => ({ kind: 'said', said }))
      ;(call.turns.at(-1) as Turn).did.push(...questions.slice(from, i).map((question): Did => ({ kind: 'question', question })))
      call.turns.push({ time: c.time, told, did: [], from: knows.takes, takes: knows.takes, input: c.input, event: c.event })
    }
  }
  const handed = (c: LineCall): void => {
    knows.trips++
    for (const x of entriesOf(c.body)) {
      if (x.verb === ASK) knows.asked(x).forEach(sent)
      if (x.verb !== END) continue
      const end = readRootEnd(x.body), call = byCall.get(callKey(end.link, end.ask))
      if (call === undefined) strange(`an end of call ${end.ask} on link ${end.link}, no call the life ran`)
      else turnOf(call).did.push({ kind: 'end', end })
    }
  }

  for (const c of line) {
    const turns = c.kind === KIND.take && !taking
    // A step that handed nothing in ended at its last call: a take begins another, and so does any
    // call at a later tick. A step's calls are all made at one.
    if (open && (turns || (c.kind !== KIND.take && c.time !== now))) open = false
    at = c
    if (!open) {
      begin()
      if (turns) taking = true
      ended(false)
    }
    if (c.kind === KIND.take) took(c)
    else if (c.kind === KIND.step) asked(c)
    else if (c.kind === KIND.handIn) {
      handed(c)
      open = false
    } else if (c.kind === KIND.open) knows.opens(c)
  }
  return calls
}
