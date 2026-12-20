// A SKETCH, throwaway (sketches/ai-change/README.md): world/calls.ts, copied at v5 87e3ecb9 and
// bent to compare two versions of an app's methods. What changed from the copy: a call goes on
// after its first difference, fed the recorded answers (a stand-in for a fork: it assumes the
// kernel would have answered the new code's write as it answered the old one's), every hand-in
// and own ask of each call is kept on both sides, and each call comes back as a `CallDiff`
// (decoded in diff.ts). The text below is the copy's.
//
// The replay of one method call (spec/RECORDER.md 2.8, as built at R9): each call a server life
// ran, its handler run again alone, fed by the replayed kernel, and held to what the run handed
// down, hand-in by hand-in and own ask by own ask.
//
// For each server life it replays the tape through the WASM build's `full_replay_lines`, which
// gives what each line call gave the main thread (a take's bytes, an open's number), and walks
// the life's steps as the main thread took them: a turn from a take that gives bytes to the one
// that gives none, then app code's calls, then at most one hand-in. Each kind 2 item starts a
// call of its own: a fresh handler table, a fresh `Run` (server/run.ts) with the place the main
// thread gives it, and, at its first own ask, a `Client` of its own on the line, made as the
// life's client stood then. Only the call's own items reach it: its writes' answers, its
// group's leadership, its resource's close, and the answers to its own stream's asks, each
// with the ask number its own client gave that copy. At each step's end, after a macrotask, the
// run's entries must be the recorded hand-in entries of its call, byte for byte, and its
// client's asks the recorded asks of the run's stream, byte for byte once the ask number, the
// stream id and the resource check are set to the recorded ones. The first difference ends that
// call's replay and is named; the other calls go on.
//
// It runs only where every step of the main thread is on the tape: a configuration whose main
// thread steps in turns that take nothing (a reader's due, a deriver's pause) has steps a tape
// cannot show, and none of those runs a method.
import { Run, type Handler, type Own, type Place } from '../../server/run.ts'
import { ANSWERS, CALL, LEADERSHIP, MORE, OPENED, type Group, type Item, readItems } from '../../server/items.ts'
import type { Client, Resource } from '../../client/src/client.ts'
import type { MakeClient } from '../../server/main.ts'
import type { Stream } from '../../client/src/session.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { type Answer, DONE, hasReason, putAnswer } from '../../client/src/codec/answer.ts'
import { type Ask, encodeAskCall, encodeAskItem, putAsk, readAsk, readAskWrite } from '../../client/src/codec/ask.ts'
import { ASK, beginFrame, readFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { readCall } from '../../world/bytes.ts'
import { type SeedTrace, type ServerTrace, events, layout } from '../../world/tape.ts'
import type { RunInfo, Sim } from '../../world/wasm.ts'
import { OWN, methodTable } from '../../world/server-app.ts'

/** The tape's kinds the walk reads (SHAPES 11.10). */
const TICK = 3, HAND_IN = 8, TAKE = 11, OPEN = 14, DIGEST = 17
/** The line calls' kinds: one record each in the line view. */
const LINE_KINDS: ReadonlySet<number> = new Set([HAND_IN, TAKE, 12, 13, OPEN, 15, 19, 22])
/** Call 1's verb for a run's hand-in. */
const HAND = 0
/** A run stream's id in a call's own client: the recorded one is set in its place before a compare. */
const RUN_STREAM = 1n
/** The bytes a call's client draws its session id from: never the run stream's. */
const SESSION_BYTE = 0x11
/** A write's resend span is 1,000 ms and the drawn 2 bytes mod 1,001 (client/src/client.ts). */
const SPAN_BASE = 1000

/** A handler table for a call to resource `name`: a fresh one each call, or null when it has none. */
export type Tables = (name: string) => Readonly<Record<string, Handler>> | null

/**
 * The world's tables: `totals`' methods, made anew for each call, each write watched as a life's
 * table watches it (one `then`), so a handler meets the same promises it met in the run.
 */
export const worldTables: Tables = (name) => (name === OWN
  ? methodTable((at, v) => {
    const h = at.set(v)
    h.then(() => {}, () => {})
    return h
  }) as unknown as Readonly<Record<string, Handler>>
  : null)

/**
 * Runs `make` with the world's seeded bytes drawn from `fill`: a call's client draws its session
 * id and its resend span there. The runner sets its process's bytes so; a lone replay puts a world
 * in place.
 */
export type Draws = <T>(fill: (into: Uint8Array) => void, make: () => T) => T

/** What the replay needs from the runner: a client maker on the line, its draws, and the tables. */
export interface Feed {
  readonly sim: Sim
  readonly makeClient: MakeClient
  readonly draws: Draws
  readonly tables: Tables
  /**
   * The sketch's stand-ins (README.md). `ends`: a callee's new end, by its call's key, fed to its
   * caller in place of the recorded answer. `assume`: a write or own ask the record holds no answer
   * for is answered `done` at the next step, as a judge on a fork might.
   */
  readonly ends?: ReadonlyMap<string, Moved>
  readonly assume?: boolean
}

/** A call's end as the new code made it: a value, or a refusal's code and reason. */
export type NewEnd = { returned: true, value: unknown } | { returned: false, code: number, reason: string | null }

/** A callee whose end moved: what the record holds, and what the new code made. */
export interface Moved { readonly was: NewEnd, readonly now: NewEnd }

/** A call's key across servers: the stream its ask rides, its number there and its call id. */
export const keyOf = (a: Ask): string => `${a.numbers.stream}:${a.numbers.number}:${a.callId}`

/** A made-up answer: `done`, or a callee's new end, in the place of `said`. */
const madeAnswer = (said: Answer, end: NewEnd | null): Answer => {
  const blank = { ...said, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null }
  if (end === null) return { ...blank, code: DONE }
  if (end.returned) return { ...blank, code: DONE, result: { value: end.value } }
  // A reason rides only with a code that carries one (SHAPES 11.7): elsewhere the caller never sees it.
  return { ...blank, code: end.code, reason: hasReason(end.code) ? end.reason ?? '' : null }
}

/** One call, as the record holds it and as the new code ran it, for diff.ts to read. */
export interface CallDiff {
  readonly server: number
  readonly life: number
  readonly link: number
  readonly ask: number
  readonly resource: string
  readonly method: string
  readonly path: readonly (string | number)[]
  readonly arg: unknown
  /** The first difference, as the copy names it, or null when the call is the same. */
  readonly differs: string | null
  /** The recorded hand-ins of the call, and the new code's. */
  readonly was: readonly Uint8Array[]
  readonly now: readonly Uint8Array[]
  /** The recorded own asks of the call's stream, and the new code's. */
  readonly wasAsks: readonly Ask[]
  readonly nowAsks: readonly Ask[]
  /** What the stand-in could not feed: an answer no record holds, so the new code waited on it. */
  readonly unfed: readonly string[]
  /** The call's key (keyOf its recorded ask), so a caller can be fed its new end. */
  readonly key: string
  /** Answers the stand-ins made up for it: a callee's new end, or `done` for a new write. */
  readonly madeUp: readonly string[]
  /** Whether the new code's run ended (its last hand-in went down and every write was answered). */
  readonly ended: boolean
}

/** What a seed's calls came to. */
export interface CallsResult {
  /** The first difference, named, or null when every call replays the same. */
  readonly red: string | null
  readonly calls: number
  /** The recorded hand-in entries and own asks the replays were held to. */
  readonly entries: number
  readonly asks: number
  /** Each call, both sides. */
  readonly diffs: readonly CallDiff[]
}

/** One macrotask: every microtask queued before it runs first, as the runner waits before `finish()`. */
const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

const same = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, k) => x === b[k])
const sameId = (a: Uint8Array, b: Uint8Array): boolean => same(a, b)
const groupKey = (g: Group): string => `${Array.from(g.id, (b) => b.toString(16).padStart(2, '0')).join('')}:${g.group}`

/** One record of the line view: the call's kind, its input's number, what it gave, and a take's bytes. */
interface LineRec { kind: number, input: number, line: number, bytes: Uint8Array | null }

const readView = (view: Uint8Array): LineRec[] => {
  const out: LineRec[] = []
  const dv = new DataView(view.buffer, view.byteOffset, view.byteLength)
  for (let at = 0; at < view.length;) {
    const kind = view[at] as number
    const input = dv.getUint32(at + 1, true)
    const line = Number(dv.getBigUint64(at + 5, true))
    at += 13
    let bytes: Uint8Array | null = null
    if (kind === TAKE || kind === 13) {
      bytes = view.subarray(at, at + line)
      at += line
    }
    out.push({ kind, input, line, bytes })
  }
  return out
}

/** One call 1 entry: its verb, flags and body, and its message's bytes (an own ask's, as the tape holds it). */
interface Entry { link: number, verb: number, flags: number, body: Uint8Array, message: Uint8Array }

const readEntries = (buf: Uint8Array): Entry[] => {
  const r = new Reader(buf)
  const out: Entry[] = []
  while (!r.done()) {
    const link = r.u32()
    const at = r.at
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    out.push({ link, verb, flags, body, message: buf.subarray(at, r.at) })
  }
  return out
}

/** A hand-in's call: its link and ask number (SHAPES 10.2 field 2, after the group's 18 bytes). */
const handCall = (body: Uint8Array): { link: number, ask: number } => {
  const r = new Reader(body)
  r.take(18)
  return { link: r.u32(), ask: r.varint() }
}

/** A hand-in read into its parts, for naming where two differ. */
export interface HandParts { head: Uint8Array, end: Uint8Array, writes: { number: number, bytes: Uint8Array }[] }

export const handParts = (body: Uint8Array): HandParts => {
  const r = new Reader(body)
  r.take(18)
  r.u32()
  r.varint()
  const head = body.subarray(0, r.at)
  const from = r.at
  const outcome = r.u8()
  if (outcome === 1) readValue(r)
  else if (outcome === 2) { r.u8(); readValue(r) }
  const end = body.subarray(from, r.at)
  const count = r.varint()
  const writes: { number: number, bytes: Uint8Array }[] = []
  for (let k = 0; k < count; k++) {
    const number = r.varint()
    const at = r.at
    readAskWrite(r)
    writes.push({ number, bytes: body.subarray(at, r.at) })
  }
  return { head, end, writes }
}

/** Where two hand-ins of one call part: its head, its end, or its write by number. */
const handDiffers = (got: Uint8Array, want: Uint8Array): string => {
  const g = handParts(got), w = handParts(want)
  if (!same(g.head, w.head)) return 'its head'
  if (!same(g.end, w.end)) return 'its end'
  for (let k = 0; k < Math.max(g.writes.length, w.writes.length); k++) {
    const a = g.writes[k], b = w.writes[k]
    if (a === undefined || b === undefined || a.number !== b.number || !same(a.bytes, b.bytes)) return `its write ${(a ?? b as { number: number }).number}`
  }
  return 'its bytes'
}

/** An ask's message with the three fields the life's client owns set to `rec`'s: the ask number, the stream id and the check. */
const normal = (got: Ask, rec: Ask): Uint8Array => {
  const w = new Writer(64)
  putAsk(w, { ...got, ask: rec.ask, check: rec.check, numbers: { ...got.numbers, stream: rec.numbers.stream } as Ask['numbers'] })
  return w.copy()
}

/** The first field where two asks part, the three the life's client owns aside. */
const askDiffers = (got: Ask, rec: Ask): string => {
  const g = got.numbers, r = rec.numbers
  const bodyOf = (a: Ask): string => a.item !== null ? Array.from(encodeAskItem(a.item).bytes).join() : a.call !== null ? Array.from(encodeAskCall(a.call).bytes).join() : ''
  const fields: [string, unknown, unknown][] = [
    ['kind', got.kind, rec.kind], ['resource', Array.from(got.resource).join(), Array.from(rec.resource).join()],
    ['number', g.number, r.number], ['floor', g.floor, r.floor], ['number before', g.before, r.before],
    ['copy', got.copy, rec.copy], ['call id', got.callId, rec.callId], ['time left', got.timeLeft, rec.timeLeft],
    ['stage', got.stage, rec.stage], ['row', JSON.stringify(got.rows), JSON.stringify(rec.rows)], ['path', JSON.stringify(got.path), JSON.stringify(rec.path)],
    [got.item !== null ? 'item' : 'method and argument', bodyOf(got), bodyOf(rec)],
  ]
  const f = fields.find(([, a, b]) => a !== b)
  return f === undefined ? 'its bytes' : `its ${f[0]}`
}

/** One own ask the life's client sent, as a hand-in carried it. */
interface LifeAsk { ask: Ask, message: Uint8Array }

/** A resource the life opened: its name, and its id and layout once kind 10 came. */
interface Res { name: string, id: Uint8Array | null, layout: readonly { first: number, len: number, group: number }[] }

/** One call replayed. */
class Replayed {
  readonly name: string
  readonly link: number
  readonly ask: number
  readonly what: string
  run: Run | null = null
  client: Client | null = null
  resource: Resource | null = null
  /** Whether its client asked for a drain. */
  drain = false
  /** The recorded stream its run's own asks ride, once found. */
  stream: bigint | null = null
  /** Its client's ask number for each recorded copy, by the recorded ask number. */
  readonly asks = new Map<number, number>()
  /** Its client's hint, by the resource it names, until the life's client learned that resource. */
  readonly hints = new Map<string, number>()
  /** Its run's hand-ins held so far. */
  hands = 0
  /** Its first difference, or null. */
  differs: string | null = null
  method = ''
  path: (string | number)[] = []
  arg: unknown = undefined
  readonly was: Uint8Array[] = []
  readonly now: Uint8Array[] = []
  readonly wasAsks: Ask[] = []
  readonly nowAsks: Ask[] = []
  readonly unfed: string[] = []
  readonly madeUp: string[] = []
  key = ''
  /** New writes (by number) and own asks (by its client's ask number) waiting for an assumed `done`. */
  readonly owed: { write?: number, ask?: number, text: string }[] = []

  constructor(name: string, link: number, ask: number, what: string) {
    this.name = name
    this.link = link
    this.ask = ask
    this.what = what
  }
}

/** A frame of one message, as the main thread hands an answer to the life's client. */
const frameOf = (message: Uint8Array): Uint8Array => {
  const f = new Writer(message.length + 16)
  beginFrame(f)
  f.raw(message)
  sealFrame(f)
  return f.copy()
}

/** An ANSWER message: `a` with its ask number set to `ask`. */
const answerTo = (a: Answer, ask: number): Uint8Array => {
  const w = new Writer(64)
  putAnswer(w, { ...a, ask })
  return w.copy()
}

/** The step the walk is in: none, a life's start, a turn's takes, or after them. */
type Phase = 'idle' | 'start' | 'turn' | 'after'

/**
 * Replays each call of one server life. `tape` is the life's, `journal` the server's. Gives the
 * calls' count and the first difference, named, or null; throws when the walk itself cannot go
 * on (a line view that is not the tape's, an entry of a call it never saw).
 */
const replayLife = async (feed: Feed, view: Uint8Array, server: number, life: number, tape: Uint8Array, counts: { calls: number, entries: number, asks: number }, diffs: CallDiff[]): Promise<string | null> => {
  const recs = readView(view)
  const evs = events(tape)
  // The life's client's resend span: its writes' time left (pick: field 9 holds it).
  let span: number | null = null
  for (const [e, ev] of evs.entries()) {
    if (ev.kind !== HAND_IN) continue
    for (const x of readEntries(ev.body)) {
      if (x.verb !== ASK) continue
      const a = readAsk(x.flags, x.body)
      if (a.kind !== 'write') continue
      if (span !== null && span !== a.timeLeft) throw new Error(`server ${server} life ${life}: event ${e}: the life's writes have two resend spans, ${span} and ${a.timeLeft}`)
      span = a.timeLeft
    }
  }
  const spanBytes = span === null ? [0, 0] : [(span - SPAN_BASE) & 0xff, (span - SPAN_BASE) >> 8]
  const fill = (): ((into: Uint8Array) => void) => {
    const script = [...new Array<number>(8).fill(SESSION_BYTE), ...spanBytes]
    let k = 0
    return (into) => { for (let i = 0; i < into.length; i++) into[i] = script[k++] ?? 0 }
  }

  const byNumber = new Map<number, Res>()
  const byName = new Map<string, number>()
  const closedNames = new Set<string>()
  const closedIds: Uint8Array[] = []
  const leads = new Map<string, { leads: boolean, term: number }>()
  const lifeAsks = new Map<number, LifeAsk>()
  const seen = new Set<bigint>()
  /** What the life's client learned of each resource: the check of the first answer that carried one. */
  const learned = new Map<string, Answer>()
  const calls: Replayed[] = []
  const byCall = new Map<string, Replayed>()
  let clientMade = false
  let red: string | null = null
  let lastTick = 0, now = 0, before = 0
  /** The step the walk is in, an object so the steps' helpers and the walk see one value. */
  const st: { phase: Phase } = { phase: 'idle' }
  let at = { input: 0, event: 0 }
  /** Where the last line call was: a step with no hand-in ends there. */
  let last = at

  const differ = (c: Replayed, item: string): void => {
    if (c.differs !== null) return
    c.differs = `server ${server} life ${life} call ${c.ask} on link ${c.link} (${c.what}): differs at input ${at.input} (event ${at.event}): ${item}`
    red ??= c.differs
  }

  /** Tells a call's client what the life's client learned of `name`, as a done to its hint. */
  const teach = (c: Replayed, name: string): void => {
    const hint = c.hints.get(name), said = learned.get(name)
    if (hint === undefined || said === undefined || c.client === null) return
    c.hints.delete(name)
    c.client.deliver(0, frameOf(answerTo({ ...said, code: DONE, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null }, hint)))
  }

  /** Drains a call's client: its hints kept by name, its asks on the run's stream given. */
  const drained = (c: Replayed): Ask[] => {
    const out: Ask[] = []
    const d = (c.client as Client).drain()
    if (d.dial.length > 0 || d.close.length > 0) throw new Error('a call\'s client dialed or closed a link')
    for (const f of d.frames) {
      for (const m of readFrame(f.bytes).messages) {
        if (m.verb !== ASK) throw new Error(`a call's client sent a message of verb ${m.verb}`)
        const a = readAsk(m.flags, m.body)
        if (a.kind === 'hint') {
          if (a.check !== null) c.hints.set(a.check.name, a.ask)
          continue
        }
        out.push(a)
      }
    }
    return out
  }

  /** The place the main thread gives a run, its own asks through the call's own client. */
  const own = (c: Replayed): Own | null => {
    if (c.client === null) {
      // Made as the life's client stood: its clock the life's step before, or this step's when the
      // life made its client in this step; its span the life's.
      const at0 = clientMade ? before : now
      c.client = feed.draws(fill(), () => feed.makeClient({ line: true, wake: () => { c.drain = true }, fault: (_l, e) => { throw e }, now: at0, print: () => {} }))
      c.resource = c.client.resource(c.name, ['line'])
      drained(c)
      c.drain = false
      for (const name of [...c.hints.keys()]) teach(c, name)
    }
    const client = c.client
    c.resource = client.resource(c.name, ['line'])
    return { client, resource: c.resource, stream: (): Stream => client.stream(RUN_STREAM, false) }
  }

  const item = (it: Item): void => {
    switch (it.kind) {
      case LEADERSHIP: {
        leads.set(groupKey(it.group), { leads: it.gained, term: it.term })
        for (const c of calls) {
          const p = c.run?.place
          if (p === undefined || p.group === null || p.group !== it.group.group || !sameId(p.id, it.group.id) || (it.gained && it.term <= p.term)) continue
          c.run?.lose()
        }
        return
      }
      case OPENED: {
        const r = byNumber.get(it.number)
        if (r === undefined) throw new Error(`resource ${it.number} opened, which the life never opened`)
        r.id = it.id.slice()
        r.layout = it.layout
        return
      }
      case CALL: {
        const ask = it.ask, call = ask.call
        if (call === null) throw new Error(`call ${ask.ask} carries no method`)
        const number = ask.check !== null ? byName.get(ask.check.name) : [...byNumber.entries()].find(([, x]) => x.id !== null && sameId(x.id, ask.resource))?.[0]
        const r = number === undefined ? undefined : byNumber.get(number)
        const gone = ask.check !== null ? closedNames.has(ask.check.name) && (r === undefined || r.id === null) : r === undefined && closedIds.some((x) => sameId(x, ask.resource))
        if (gone) return
        if (r === undefined || r.id === null) throw new Error(`call ${ask.ask} on link ${it.link} to a resource the life has not opened`)
        const id = r.id, layout = r.layout
        const groupOf = (slot: number): number => {
          const run = layout.find((x) => slot >= x.first && slot < x.first + x.len)
          if (run === undefined) throw new Error(`slot ${slot} is in no run of ${r.name}'s layout`)
          return run.group
        }
        let group: number | null = null, term = 0
        if (ask.rows.length > 0) {
          group = groupOf(slotOfStep(ask.rows[0] as string | number))
          const lead = leads.get(groupKey({ id, group }))
          if (lead === undefined || !lead.leads) throw new Error(`call ${ask.ask} on link ${it.link} to group ${group}, which the life does not lead`)
          term = lead.term
        }
        const c = new Replayed(r.name, it.link, ask.ask, `${call.method} on ${[r.name, ...ask.rows, ...ask.path].join('.')}`)
        c.method = call.method
        c.key = keyOf(ask)
        c.path = [...ask.rows, ...ask.path]
        c.arg = call.arg
        const key = `${it.link}:${ask.ask}`
        if (byCall.has(key)) throw new Error(`call ${ask.ask} on link ${it.link} came up twice`)
        byCall.set(key, c)
        calls.push(c)
        counts.calls++
        const place: Place = { link: it.link, ask: ask.ask, name: r.name, id, group, term, groupOf, own: () => own(c) }
        const handler = feed.tables(r.name)?.[call.method]
        if (handler === undefined) {
          c.run = Run.none(place, call.method)
          return
        }
        c.run = new Run(place)
        c.run.start(handler, call.arg, [...ask.rows, ...ask.path])
        return
      }
      case ANSWERS: {
        if (it.number > 0) {
          const c = byCall.get(`${it.link}:${it.ask}`)
          if (c === undefined) throw new Error(`an answer to write ${it.number} of call ${it.ask} on link ${it.link}, a call the life never ran`)
          // Fed even after a difference: the stand-in for a fork assumes the same answer.
          if (c.run?.answered(it.number, it.said) !== true) differ(c, `an answer to its write ${it.number}, which its run did not hand in`)
          return
        }
        const sent = lifeAsks.get(it.ask)
        if (sent === undefined) throw new Error(`an answer to own ask ${it.ask}, which no hand-in of the life sent`)
        // What the life's client learned of a resource, from the first answer with a check.
        const check = it.said.check
        if (check !== null) {
          const name = [...byNumber.values()].find((x) => x.id !== null && sameId(x.id, check.resource))?.name ?? sent.ask.check?.name
          if (name !== undefined && !learned.has(name)) {
            learned.set(name, it.said)
            for (const c of calls) teach(c, name)
          }
        }
        const stream = sent.ask.numbers.stream
        const c = calls.find((x) => x.stream === stream)
        if (c === undefined || c.client === null) return
        const mine = c.asks.get(it.ask)
        if (mine === undefined) return
        // The stand-in: a callee whose new end moved is answered by it, not by the record.
        // Only where the caller was told the callee's recorded end: an `unknown` or a `timeout` stays.
        const m = sent.ask.call === null ? undefined : feed.ends?.get(keyOf(sent.ask))
        const told = m !== undefined && it.said.code === (m.was.returned ? DONE : m.was.code)
        if (told) c.madeUp.push(`own ask ${sent.ask.callId} (call ${sent.ask.call?.method}): the callee's new end`)
        c.client.deliver(0, frameOf(answerTo(told ? madeAnswer(it.said, (m as Moved).now) : it.said, mine)))
        return
      }
      default:
    }
  }

  /** A step's end: each run's entries against the recorded ones, then each call's client ticked and drained. */
  const finish = (hand: Uint8Array | null): void => {
    const entries = hand === null ? [] : readEntries(hand)
    const recAsks: LifeAsk[] = []
    for (const x of entries) {
      if (x.verb === ASK) {
        const a = readAsk(x.flags, x.body)
        const l = { ask: a, message: x.message }
        lifeAsks.set(a.ask, l)
        recAsks.push(l)
        continue
      }
      if (x.verb !== HAND) throw new Error(`call 1: an entry of verb ${x.verb}`)
      const k = handCall(x.body)
      if (!byCall.has(`${k.link}:${k.ask}`)) throw new Error(`a hand-in of call ${k.ask} on link ${k.link}, a call the life never ran`)
    }
    for (const c of calls) {
      if (c.run === null) continue
      const got = c.run.entries()
      const want = entries.filter((x) => x.verb === HAND && handCall(x.body).link === c.link && handCall(x.body).ask === c.ask)
      counts.entries += want.length
      c.now.push(...got)
      c.was.push(...want.map((x) => x.body))
      for (let k = 0; k < Math.max(got.length, want.length); k++) {
        const g = got[k], w = want[k]
        const h = c.hands + k + 1
        if (g === undefined) differ(c, `hand-in ${h}: none where the run made one`)
        else if (w === undefined) differ(c, `hand-in ${h}: one the run did not make`)
        else if (!same(g, w.body)) differ(c, `hand-in ${h}: ${handDiffers(g, w.body)}`)
        if (c.differs !== null) break
      }
      c.hands += want.length
      if (feed.assume === true) {
        const recorded = new Set(c.was.flatMap((b) => handParts(b).writes.map((x) => x.number)))
        for (const g of got) {
          for (const x of handParts(g).writes) {
            if (recorded.has(x.number)) continue
            c.unfed.push(`its write ${x.number}: no recorded answer`)
            c.owed.push({ write: x.number, text: `its write ${x.number}: assumed done` })
          }
        }
      }
    }
    for (const c of calls) {
      if (c.client === null) continue
      c.client.tick(now)
      const got = c.drain ? drained(c) : []
      c.drain = false
      c.nowAsks.push(...got)
      if (c.stream === null && got.length > 0) {
        // The run's stream: new in this hand-in, no other call's, its asks here the replay's.
        const taken = new Set(calls.map((x) => x.stream))
        const fresh = [...new Set(recAsks.map((x) => x.ask.numbers.stream))].filter((s) => !seen.has(s) && !taken.has(s))
        const fits = fresh.find((s) => {
          const on = recAsks.filter((x) => x.ask.numbers.stream === s)
          return on.length === got.length && on.every((x, k) => same(normal(got[k] as Ask, x.ask), x.message))
        })
        // None fits whole: one new stream of the same shape (its asks' kinds, call ids and
        // copies) is the run's, so the compare below names the field that differs.
        const shape = (a: Ask): string => `${a.kind} ${a.callId} ${a.copy}`
        const shaped = fresh.filter((s) => {
          const on = recAsks.filter((x) => x.ask.numbers.stream === s)
          return on.length === got.length && on.every((x, k) => shape(x.ask) === shape(got[k] as Ask))
        })
        const stream = fits ?? (shaped.length === 1 ? shaped[0] : undefined)
        if (stream === undefined) {
          differ(c, 'its first own asks: no new stream of the step\'s hand-in')
          for (const g of got) {
            c.unfed.push(`own ask ${g.callId} copy ${g.copy}: no recorded ask to take its answer from`)
            if (feed.assume === true) c.owed.push({ ask: g.ask, text: `own ask ${g.callId}: assumed done` })
          }
          continue
        }
        c.stream = stream
      }
      if (c.stream === null) continue
      const want = recAsks.filter((x) => x.ask.numbers.stream === c.stream)
      counts.asks += want.length
      c.wasAsks.push(...want.map((x) => x.ask))
      for (let k = 0; k < Math.max(got.length, want.length); k++) {
        const g = got[k], w = want[k]
        const name = (a: Ask): string => `own ask ${a.callId} copy ${a.copy}`
        if (g === undefined) differ(c, `${name((w as LifeAsk).ask)}: none where the run made one`)
        else if (w === undefined) {
          differ(c, `${name(g)}: one the run did not make`)
          c.unfed.push(`${name(g)}: no recorded ask to take its answer from`)
          if (feed.assume === true) c.owed.push({ ask: g.ask, text: `${name(g)}: assumed done` })
        } else {
          if (!same(normal(g, w.ask), w.message)) differ(c, `${name(w.ask)}: ${askDiffers(g, w.ask)}`)
          // The stand-in: the recorded answer goes to the new ask in its place, same or not.
          c.asks.set(w.ask.ask, g.ask)
        }
      }
    }
    for (const x of recAsks) seen.add(x.ask.numbers.stream)
    if (recAsks.length > 0) clientMade = true
  }

  const begin = async (p: Phase): Promise<void> => {
    // The stand-in's owed answers, as at the next take.
    for (const c of calls) {
      for (const o of c.owed.splice(0)) {
        c.madeUp.push(o.text)
        // A made-up version: no judge gave one (the stand-in's mark: epoch 0, sequence 1).
        const blank: Answer = { ask: 0, stage: 0, code: DONE, version: { epoch: 0, seq: 1 }, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null }
        if (o.write !== undefined) c.run?.answered(o.write, blank)
        if (o.ask !== undefined) c.client?.deliver(0, frameOf(answerTo(blank, o.ask)))
      }
    }
    // What the last step's finish settled runs before the next step, as between the runner's steps.
    await macrotask()
    before = now
    now = lastTick
    st.phase = p
  }

  let k = 0, input = 0
  for (const [e, ev] of evs.entries()) {
    if (ev.kind !== DIGEST) input++
    if (ev.kind === TICK) {
      lastTick = Number(new DataView(ev.body.buffer, ev.body.byteOffset + 8, 8).getBigUint64(0, true))
      continue
    }
    if (!LINE_KINDS.has(ev.kind)) continue
    const rec = recs[k++]
    if (rec === undefined || rec.kind !== ev.kind || rec.input !== input) throw new Error(`server ${server} life ${life}: the line view's record ${k} is not event ${e}'s`)
    if (ev.kind === TAKE && rec.line > 0 && st.phase !== 'turn') {
      // A turn begins: the step before it, if it handed nothing in, ends at its last call.
      if (st.phase !== 'idle') {
        at = last
        await macrotask()
        finish(null)
      }
      await begin('turn')
    }
    at = last = { input, event: e }
    if (ev.kind === TAKE) {
      // A take that ends without kind 13 left nothing behind (SHAPES 10.3; since H4c): the turn's
      // takes are over, as at a take that gave nothing.
      let more = false
      if (rec.line > 0) {
        for (const it of readItems(rec.bytes as Uint8Array, rec.line)) {
          if (it.kind === MORE) more = true
          else item(it)
        }
      }
      if (!more && st.phase === 'turn') {
        // The turn's takes are over: the runner waits one macrotask before `finish()`.
        st.phase = 'after'
        await macrotask()
      }
      continue
    }
    if (st.phase === 'idle') await begin('start')
    if (ev.kind === HAND_IN) {
      // App code's calls after the takes may have queued reactions: they run before `finish()`.
      await macrotask()
      finish(ev.body)
      st.phase = 'idle'
      continue
    }
    if (ev.kind === OPEN) {
      const c = readCall(OPEN, ev.body)
      if (c['kind'] === 'open') {
        const name = c['name'] as string
        byNumber.set(rec.line, { name, id: null, layout: [] })
        byName.set(name, rec.line)
      } else {
        const number = Number(c['resource'])
        const r = byNumber.get(number)
        if (r === undefined) continue
        byNumber.delete(number)
        byName.delete(r.name)
        closedNames.add(r.name)
        if (r.id !== null) closedIds.push(r.id)
        for (const x of calls) if (x.name === r.name) x.run?.closed()
      }
    }
  }
  if (st.phase !== 'idle') {
    at = last
    await macrotask()
    finish(null)
  }
  await macrotask()
  for (const c of calls) {
    diffs.push({
      server, life, link: c.link, ask: c.ask, resource: c.name, method: c.method, path: c.path, arg: c.arg,
      differs: c.differs, was: c.was, now: c.now, wasAsks: c.wasAsks, nowAsks: c.nowAsks, unfed: c.unfed,
      ended: c.run?.done ?? true, key: c.key, madeUp: c.madeUp,
    })
  }
  return red
}

/** Replays every call of every server life of a seed's trace. */
export const replayCalls = async (feed: Feed, trace: SeedTrace): Promise<CallsResult> => {
  const run = trace.run
  if (run === undefined) throw new Error('the trace has no run.txt: a replay cannot make its Node')
  const counts = { calls: 0, entries: 0, asks: 0 }
  const diffs: CallDiff[] = []
  let red: string | null = null
  for (const [s, t] of (trace as ServerTrace[]).entries()) {
    for (const [l, tape] of t.tapes.entries()) {
      const view = feed.sim.replayLines(run, s, l + 1, layout({ tapes: [tape], journal: t.journal }))
      if (typeof view === 'string') throw new Error(`server ${s} life ${l + 1}: its tape does not replay: ${view}`)
      const r = await replayLife(feed, view, s, l + 1, tape, counts, diffs)
      red ??= r
    }
  }
  return { red, ...counts, diffs }
}

/**
 * The sketch's real half: every call of a real run's folder, as `io`'s example `trace` wrote it
 * (a life's tape and its line view, replayed native). A life with a gap is named and passed over.
 */
export const replayReal = async (feed: Feed, servers: readonly (readonly { l: number, tape: Uint8Array, views: () => string | { sent: Uint8Array, lines: Uint8Array } }[])[]): Promise<CallsResult & { gaps: string[] }> => {
  const counts = { calls: 0, entries: 0, asks: 0 }
  const diffs: CallDiff[] = []
  const gaps: string[] = []
  let red: string | null = null
  for (const [s, lives] of servers.entries()) {
    for (const x of lives) {
      const v = x.views()
      if (typeof v === 'string') {
        gaps.push(`server ${s} life ${x.l}: ${v}`)
        continue
      }
      const r = await replayLife(feed, v.lines, s, x.l, x.tape, counts, diffs)
      red ??= r
    }
  }
  return { red, ...counts, diffs, gaps }
}

/** The call replay's counts over a run's seeds, for its line on the error stream. */
export interface CallCounts { seeds: number, calls: number, entries: number, asks: number, ms: number }

/**
 * The `call-replay` monitor in the runner: each seed's calls replayed at its end, counted. Gives
 * the red text, or null; a walk that cannot go on gives why.
 */
export class CallReplay {
  readonly counts: CallCounts = { seeds: 0, calls: 0, entries: 0, asks: 0, ms: 0 }

  async seed(feed: Feed, trace: SeedTrace): Promise<string | null> {
    const t0 = performance.now()
    let r: CallsResult
    try {
      r = await replayCalls(feed, trace)
    } catch (e) {
      // A walk that cannot go on is red too: the tape and the line view do not tell one story.
      return e instanceof Error ? e.message : String(e)
    }
    const c = this.counts
    c.seeds++
    c.calls += r.calls
    c.entries += r.entries
    c.asks += r.asks
    c.ms += performance.now() - t0
    return r.red
  }
}

/** R9's line, on the error stream beside R5's: a configuration's calls replayed a seed, and their time. */
export const callsLine = (config: string, c: CallCounts, before: CallCounts): string => {
  const n = c.seeds - before.seeds
  const per = (k: keyof CallCounts): string => (n === 0 ? '0' : ((c[k] - before[k]) / n).toFixed(1))
  return `call-replay ${config}: ${n} seeds; a seed: ${per('calls')} calls, ${per('entries')} hand-ins, ${per('asks')} own asks, ${per('ms')} ms (provisional)\n`
}
