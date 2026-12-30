// The replay of one method call (spec/RECORDER.md 2.8): each call a server life ran, its handler
// run again alone, fed by the replayed kernel, and held to what the run handed down, hand-in by
// hand-in and own ask by own ask.
//
// For each server life it replays its tapes, one a kernel thread, through the WASM build's
// `full_replay_views`, which gives what each line call gave the main thread (a take's bytes, an
// open's number), the line's hub run again over the front's records of the calls where the life
// has more than one (spec/SHELL.md 2.15), and walks the life's steps as the main thread took
// them: a turn's takes until one leaves nothing behind, then app code's calls, then at most one
// hand-in. Each kind 2 item starts a call of its own: a fresh handler table, a fresh `Run`
// (server/handler/run.ts) with the place the main thread gives it, and, at its first own ask, a `Client`
// of its own on the line, made as the life's client stood then. Only the call's own items reach
// it: its writes' answers, its group's leadership, its resource's close, and the answers to its
// own stream's asks, each with the ask number its own client gave that copy. At each step's end,
// after a macrotask, the run's entries must be the recorded hand-in entries of its call, byte for
// byte, and its client's asks the recorded asks of the run's stream, byte for byte once the ask
// number, the stream id and the resource check are set to the recorded ones. The first difference
// ends that call's replay and is named; the other calls go on.
//
// It runs only where every step of the main thread that matters to a call is on the tape. A step
// that takes nothing shows by its hand-in: one made at a later tick than the step before's calls
// is a step of its own, its client due (its lease's renew, a copy to send again). A step with
// neither, a reader's due or a deriver's pause, shows nowhere, and no configuration that has one
// runs a method.
import { Run, type Handler, type Own, type Place } from '../server/handler/run.ts'
import { ANSWERS, CALL, LEADERSHIP, MORE, OPENED, type Group, type Item, readItems } from '../server/items.ts'
import type { Client } from '../client/src/client.ts'
import type { Resource } from '../client/src/opens.ts'
import type { MakeClient } from '../server/main.ts'
import type { Stream } from '../client/src/stream.ts'
import { Reader, Writer, sameBytes as same } from '../client/src/codec/num.ts'
import { readValue } from '../client/src/codec/value.ts'
import { DONE, NO_SUCH_METHOD } from '../client/src/codec/code.ts'
import { type Answer, putAnswer } from '../client/src/codec/answer.ts'
import { type Ask, encodeAskCall, encodeAskItem, putAsk, readAsk, readAskWrite } from '../client/src/codec/ask.ts'
import { ASK, beginFrame, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { Unread } from '../client/src/unread.ts'
import { install, mono, uninstall } from '../client/src/world.ts'
import { readCall } from './bytes.ts'
import { CALL_KINDS, type LineRecord, type SeedTrace, type ServerTrace, TAPE, calledOf, entriesOf, events, isInput, layout, lineView } from './tape.ts'
import { type RunInfo, type Sim, type Threads, PROJECT } from './wasm.ts'
import { OWN, methodTable } from './server-app.ts'
import { LifeGiven, RunGiven } from './given.ts'
import { NOTES } from '../server/test/notes.ts'

/** Call 1's verb for a run's hand-in. */
const HAND = 0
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
  }, async (at, _ack, o) => { await at.get({ version: true, ...o }) }) as unknown as Readonly<Record<string, Handler>>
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
}

/** One call's replay: where it ran, what it was, its first difference or null, and the recorded hand-in entries and own asks it was held to. */
export interface CallOne { readonly server: number, readonly life: number, readonly link: number, readonly ask: number, readonly what: string, readonly differs: string | null, readonly entries: number, readonly asks: number }

/** What a seed's calls came to: the first difference the walk met, named, or null when every call replays the same; and each call, life by life. */
export interface CallsResult { readonly red: string | null, readonly calls: readonly CallOne[] }

/** One macrotask: every microtask queued before it runs first, as the runner waits before `finish()`. */
const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

const groupKey = (g: Group): string => `${Array.from(g.id, (b) => b.toString(16).padStart(2, '0')).join('')}:${g.group}`

/** A hand-in's call: its link and ask number (SHAPES 10.2 field 2, after the group's 18 bytes). */
const handCall = (body: Uint8Array): { link: number, ask: number } => {
  const r = new Reader(body)
  r.take(18)
  return { link: r.u32(), ask: r.varint() }
}

/** A hand-in read into its parts, for naming where two differ. */
interface HandParts { head: Uint8Array, end: Uint8Array, writes: { number: number, bytes: Uint8Array }[] }

const handParts = (body: Uint8Array): HandParts => {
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

/** An ask's message with the two fields the life's client owns set to `rec`'s: the ask number and the check. */
const normal = (got: Ask, rec: Ask): Uint8Array => {
  const w = new Writer(64)
  putAsk(w, { ...got, ask: rec.ask, check: rec.check })
  return w.copy()
}

/** The first field where two asks part, the two the life's client owns aside. */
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
  /** What its run was given by itself, and its reads. */
  readonly given: RunGiven
  run: Run | null = null
  client: Client | null = null
  resource: Resource | null = null
  /** Whether its client asked for a drain. */
  drain = false
  /** The stream its run's own asks ride, once made. */
  stream: bigint | null = null
  /** Its client's ask number for each recorded copy, by the recorded ask number. */
  readonly asks = new Map<number, number>()
  /** Its client's hint, by the resource it names, until the life's client learned that resource. */
  readonly hints = new Map<string, number>()
  /** Its run's hand-ins held so far. */
  hands = 0
  /** Its first difference, or null. */
  differs: string | null = null
  /** The recorded hand-in entries and own asks it was held to. */
  heldEntries = 0
  heldAsks = 0

  constructor(name: string, link: number, ask: number, what: string, given: (differ: (what: string) => void) => RunGiven, differ: (c: Replayed, what: string) => void) {
    this.name = name
    this.link = link
    this.ask = ask
    this.what = what
    this.given = given((said) => { differ(this, said) })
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
 * The events the walk reads, of a life's tapes, and whether each is a line call: the one tape's
 * under `one`; else the front's, where its records (kind 24) are the calls, each as the call it
 * holds, and an event of a call's own kind is the front's part of one.
 */
const walked = (tapes: readonly Uint8Array[], threads: Threads): { kind: number, body: Uint8Array, call: boolean }[] =>
  events(tapes[0] ?? new Uint8Array(0)).map(({ kind, body }) => {
    if (threads === 'one') return { kind, body, call: CALL_KINDS.has(kind) }
    if (kind !== TAPE.called) return { kind, body, call: false }
    const c = calledOf(body)
    if (c === null) throw new Error(`a record of ${body.length} bytes that holds no line call`)
    return { ...c, call: CALL_KINDS.has(c.kind) }
  })

/**
 * Replays each call of one server life. `tapes` and `ids` are the life's, `journal` the server's.
 * Gives the calls and the first difference, named, or null; throws when the walk itself cannot go
 * on (a line view that is not the tape's, an entry of a call it never saw).
 */
const replayLife = async (feed: Feed, run: RunInfo, server: number, life: number, [tapes, ids]: [Uint8Array[], string], journal: Uint8Array): Promise<CallsResult> => {
  const views = feed.sim.replayViews(run, server, life, tapes.length, layout({ tapes: [tapes], ids: [ids], journal }))
  if (typeof views === 'string') throw new Error(`server ${server} life ${life}: its tapes do not replay: ${views}`)
  const recs = [...lineView(views.lines)]
  const evs = walked(tapes, run.threads)
  // The line's calls, each beside what the line view says it gave.
  const lines = new Map<object, LineRecord>()
  let input0 = 0, k0 = 0
  for (const [e, ev] of evs.entries()) {
    if (isInput(ev.kind)) input0++
    if (!ev.call) continue
    const rec = recs[k0++]
    if (rec === undefined || rec.kind !== ev.kind || rec.input !== input0) throw new Error(`server ${server} life ${life}: the line view's record ${k0} is not event ${e}'s`)
    lines.set(ev, rec)
  }
  const told = new LifeGiven(evs.flatMap((ev) => { const rec = lines.get(ev); return rec === undefined ? [] : [{ kind: ev.kind, body: ev.body, rec }] }))
  // The life's client's resend span: its writes' time left (pick: field 9 holds it).
  let span: number | null = null
  for (const [e, ev] of evs.entries()) {
    if (!ev.call || ev.kind !== TAPE.handIn) continue
    for (const x of entriesOf(ev.body)) {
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
  // What a handler never read was said in the run itself: no step ticks this one.
  const unread = new Unread(mono, () => {})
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
    return { client, resource: c.resource, stream: (): Stream => client.stream(c.stream = c.given.stream(), false) }
  }

  const item = (it: Item): void => {
    switch (it.kind) {
      case LEADERSHIP: {
        leads.set(groupKey(it.group), { leads: it.gained, term: it.term })
        for (const c of calls) {
          const p = c.run?.place
          if (p === undefined || p.group === null || p.group !== it.group.group || !same(p.id, it.group.id) || (it.gained && it.term <= p.term)) continue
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
        const number = ask.check !== null ? byName.get(ask.check.name) : [...byNumber.entries()].find(([, x]) => x.id !== null && same(x.id, ask.resource))?.[0]
        const r = number === undefined ? undefined : byNumber.get(number)
        const gone = ask.check !== null ? closedNames.has(ask.check.name) && (r === undefined || r.id === null) : r === undefined && closedIds.some((x) => same(x, ask.resource))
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
        const c = new Replayed(r.name, it.link, ask.ask, `${call.method} on ${[r.name, ...ask.rows, ...ask.path].join('.')}`,
          (said) => new RunGiven(told, told.notes(it.link, ask.ask), number as number, r.name, groupOf, said), differ)
        const key = `${it.link}:${ask.ask}`
        if (byCall.has(key)) throw new Error(`call ${ask.ask} on link ${it.link} came up twice`)
        byCall.set(key, c)
        calls.push(c)
        const place: Place = { link: it.link, ask: ask.ask, name: r.name, id, group, term, groupOf, own: () => own(c), copy: () => c.given.copy(), given: c.given, print: () => {}, unread, poke: () => {} }
        const handler = feed.tables(r.name)?.[call.method]
        c.run = new Run(place)
        if (handler === undefined) c.run.deny(NO_SUCH_METHOD, call.method)
        else c.run.start(handler, call.arg, [...ask.rows, ...ask.path])
        return
      }
      case ANSWERS: {
        if (it.number > 0) {
          const c = byCall.get(`${it.link}:${it.ask}`)
          if (c === undefined) throw new Error(`an answer to write ${it.number} of call ${it.ask} on link ${it.link}, a call the life never ran`)
          if (c.differs !== null) return
          if (c.run?.answered(it.number, it.said) !== true) differ(c, `an answer to its write ${it.number}, which its run did not hand in`)
          return
        }
        const sent = lifeAsks.get(it.ask)
        if (sent === undefined) throw new Error(`an answer to own ask ${it.ask}, which no hand-in of the life sent`)
        // What the life's client learned of a resource, from the first answer with a check.
        const check = it.said.check
        if (check !== null) {
          const name = [...byNumber.values()].find((x) => x.id !== null && same(x.id, check.resource))?.name ?? sent.ask.check?.name
          if (name !== undefined && !learned.has(name)) {
            learned.set(name, it.said)
            for (const c of calls) teach(c, name)
          }
        }
        const stream = sent.ask.numbers.stream
        const c = calls.find((x) => x.stream === stream)
        if (c === undefined || c.differs !== null || c.client === null) return
        const mine = c.asks.get(it.ask)
        if (mine === undefined) return
        c.client.deliver(0, frameOf(answerTo(it.said, mine)))
        return
      }
      default:
    }
  }

  /** A step's end: each run's entries against the recorded ones, then each call's client ticked and drained. */
  const finish = (hand: Uint8Array | null): void => {
    const entries = hand === null ? [] : [...entriesOf(hand)]
    const recAsks: LifeAsk[] = []
    for (const x of entries) {
      if (x.verb === ASK) {
        const a = readAsk(x.flags, x.body)
        const l = { ask: a, message: x.message }
        lifeAsks.set(a.ask, l)
        recAsks.push(l)
        continue
      }
      if (x.verb === NOTES) continue
      if (x.verb !== HAND) throw new Error(`call 1: an entry of verb ${x.verb}`)
      const k = handCall(x.body)
      if (!byCall.has(`${k.link}:${k.ask}`)) throw new Error(`a hand-in of call ${k.ask} on link ${k.link}, a call the life never ran`)
    }
    for (const c of calls) {
      if (c.run === null) continue
      const got = c.run.entries()
      if (c.differs !== null) continue
      const want = entries.filter((x) => x.verb === HAND && handCall(x.body).link === c.link && handCall(x.body).ask === c.ask)
      c.heldEntries += want.length
      for (let k = 0; k < Math.max(got.length, want.length); k++) {
        const g = got[k], w = want[k]
        const h = c.hands + k + 1
        if (g === undefined) differ(c, `hand-in ${h}: none where the run made one`)
        else if (w === undefined) differ(c, `hand-in ${h}: one the run did not make`)
        else if (!same(g, w.body)) differ(c, `hand-in ${h}: ${handDiffers(g, w.body)}`)
        if (c.differs !== null) break
      }
      c.hands += want.length
    }
    for (const c of calls) {
      if (c.client === null) continue
      c.client.tick(now)
      const got = c.drain ? drained(c) : []
      c.drain = false
      if (c.differs !== null) continue
      if (c.stream === null) {
        if (got.length > 0) differ(c, 'own asks on no stream of its own')
        continue
      }
      const want = recAsks.filter((x) => x.ask.numbers.stream === c.stream)
      c.heldAsks += want.length
      for (let k = 0; k < Math.max(got.length, want.length); k++) {
        const g = got[k], w = want[k]
        const name = (a: Ask): string => `own ask ${a.callId} copy ${a.copy}`
        if (g === undefined) differ(c, `${name((w as LifeAsk).ask)}: none where the run made one`)
        else if (w === undefined) differ(c, `${name(g)}: one the run did not make`)
        else if (!same(normal(g, w.ask), w.message)) differ(c, `${name(w.ask)}: ${askDiffers(g, w.ask)}`)
        else c.asks.set(w.ask.ask, g.ask)
        if (c.differs !== null) break
      }
    }
    if (recAsks.length > 0) clientMade = true
  }

  const begin = async (p: Phase): Promise<void> => {
    // What the last step's finish settled runs before the next step, as between the runner's steps.
    await macrotask()
    before = now
    now = lastTick
    st.phase = p
  }

  /** The reads that ended here end in the replay. */
  const ends = (by: 'look' | 'time'): void => {
    for (const n of told.ends(by)) {
      const c = byCall.get(`${n.link}:${n.ask}`)
      if (c === undefined) throw new Error(`a note of call ${n.ask} on link ${n.link}, a call the life never ran`)
      if (c.differs === null) c.given.end(n)
    }
  }

  let input = 0
  for (const [e, ev] of evs.entries()) {
    if (isInput(ev.kind)) input++
    if (ev.kind === TAPE.tick) {
      lastTick = Number(new DataView(ev.body.buffer, ev.body.byteOffset + 8, 8).getBigUint64(0, true))
      continue
    }
    const rec = lines.get(ev)
    if (rec === undefined) continue
    // The step before, when it handed nothing in, ends at its last call: a turn begins, or this
    // call is made at a later tick. A step's calls are all made at one tick, and a step with no
    // take, whose client was due, has a hand-in alone.
    const turns = ev.kind === TAPE.take && st.phase !== 'turn'
    if (st.phase !== 'idle' && (turns || (ev.kind !== TAPE.take && now !== lastTick))) {
      at = last
      await macrotask()
      finish(null)
      st.phase = 'idle'
    }
    if (turns) await begin('turn')
    at = last = { input, event: e }
    if (turns) ends('time')
    if (ev.kind === TAPE.take) {
      told.trips++
      told.takes++
      // A take that ends without kind 13 left nothing behind (SHAPES 10.3): the turn's takes are
      // over, as at a take that gave nothing.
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
        ends('look')
        await macrotask()
      }
      continue
    }
    if (st.phase === 'idle') {
      await begin('start')
      ends('time')
    }
    if (ev.kind === TAPE.handIn) {
      // App code's calls after the takes may have queued reactions: they run before `finish()`.
      await macrotask()
      finish(ev.body)
      told.trips++
      st.phase = 'idle'
      continue
    }
    if (ev.kind === TAPE.open) {
      const c = readCall(TAPE.open, ev.body)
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
        for (const x of calls) if (x.name === r.name) {
          x.given.close()
          x.run?.closed()
        }
      }
    }
  }
  if (st.phase !== 'idle') {
    at = last
    await macrotask()
    finish(null)
  }
  await macrotask()
  for (const k of told.named) if (!byCall.has(k)) throw new Error(`server ${server} life ${life}: a note of call ${k}, a call the life never ran`)
  for (const c of calls) {
    const more = c.given.left()
    if (more !== null) differ(c, more)
  }
  return { red, calls: calls.map((c) => ({ server, life, link: c.link, ask: c.ask, what: c.what, differs: c.differs, entries: c.heldEntries, asks: c.heldAsks })) }
}

/** Replays every call of every server life of a seed's trace. */
export const replayCalls = async (feed: Feed, trace: SeedTrace): Promise<CallsResult> => {
  const run = trace.run
  if (run === undefined) throw new Error('the trace has no run.txt: a replay cannot make its Node')
  let red: string | null = null
  const calls: CallOne[] = []
  for (const [s, t] of (trace as ServerTrace[]).entries()) {
    for (const [l, tapes] of t.tapes.entries()) {
      const r = await replayLife(feed, run, s, l + 1, [tapes, t.ids?.[l] ?? '-'], t.journal)
      red ??= r.red
      calls.push(...r.calls)
    }
  }
  return { red, calls }
}

/** The recorded hand-in entries and own asks some calls were held to, together. */
export const heldOf = (calls: readonly CallOne[]): { entries: number, asks: number } =>
  calls.reduce((n, c) => ({ entries: n.entries + c.entries, asks: n.asks + c.asks }), { entries: 0, asks: 0 })

/**
 * As `replayCalls`, with no run around it, for a kept trace: in a world of its own, which gives a call's
 * client the replay's bytes, taken away again at the end. The client is loaded here, since a run
 * with the Rust clients loads none.
 */
export const replayAlone = async (sim: Sim, trace: SeedTrace): Promise<CallsResult> => {
  let bytes: ((into: Uint8Array) => void) | null = null
  install({
    now: () => 0,
    fill: (into) => {
      if (bytes === null) throw new Error('replay: seeded bytes drawn outside a call\'s client')
      bytes(into)
    },
    binds: () => true,
  })
  const draws: Draws = (fill, make) => {
    bytes = fill
    try {
      return make()
    } finally {
      bytes = null
    }
  }
  try {
    const { Client } = await import('../client/src/client.ts')
    return await replayCalls({ sim, draws, tables: worldTables, makeClient: (o) => new Client({ ...o, project: PROJECT }) }, trace)
  } finally {
    uninstall()
  }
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
    const c = this.counts, held = heldOf(r.calls)
    c.seeds++
    c.calls += r.calls.length
    c.entries += held.entries
    c.asks += held.asks
    c.ms += performance.now() - t0
    return r.red
  }
}

/** The replay's line, on the error stream: a configuration's calls replayed a seed, and their time. */
export const callsLine = (config: string, c: CallCounts): string => {
  const per = (k: keyof CallCounts): string => (c.seeds === 0 ? '0' : (c[k] / c.seeds).toFixed(1))
  return `call-replay ${config}: ${c.seeds} seeds; a seed: ${per('calls')} calls, ${per('entries')} hand-ins, ${per('asks')} own asks, ${per('ms')} ms (provisional)\n`
}
