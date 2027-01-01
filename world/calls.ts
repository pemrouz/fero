// The replay of one method call (spec/RECORDER.md 2.8): each call a server life ran, its handler
// run again alone, fed by the replayed kernel, and held to what the run handed down: its end, and own
// ask by own ask, for a call on the root; question by question for a step, a call on a row.
//
// For each server life it replays its tapes, one a kernel thread, through the WASM build's
// `full_replay_views`, which gives what each line call gave the main thread (a take's bytes, an
// open's number), the line's hub run again over the front's records of the calls where the life
// has more than one (spec/SHELL.md 2.15), and walks the life's steps as the main thread took
// them: a turn's takes until one leaves nothing behind, then app code's calls, then at most one
// hand-in. Each kind 2 item starts a call of its own, with a fresh handler table. The first
// difference ends that call's replay and is named; the other calls go on.
//
// A root call gets a fresh `Run` (server/handler/run.ts) with the place the main thread gives it,
// and, at its first own ask, a `Client` of its own on the line, made as the life's client stood then.
// Only the call's own items reach it: its resource's close, and the answers to its own stream's asks,
// each with the ask number its own client gave that copy. At each step's end, after a macrotask, the
// run's end must be the recorded hand-in entry of its call, byte for byte, and its client's asks the
// recorded asks of the run's stream, byte for byte once the ask number, the stream id and the resource
// check are set to the recorded ones.
//
// A call on a row gets a fresh `Step` (server/handler/step.ts). At each call 10 that holds a question
// of it, after a macrotask, the question it has must be the recorded one, byte for byte but for the
// bit that says it goes behind another's, which is its line's to say; and it is told what the kernel
// said to that one.
//
// It runs only where every step of the main thread that matters to a call is on the tape. A step
// that takes nothing shows by its hand-in: one made at a later tick than the step before's calls
// is a step of its own, its client due (its lease's renew, a copy to send again). A step with
// neither, a reader's due or a deriver's pause, shows nowhere, and no configuration that has one
// runs a method.
import { isDeepStrictEqual } from 'node:util'
import type { Handler } from '../server/handler/ctx.ts'
import { Run, type Own, type Place } from '../server/handler/run.ts'
import { Step } from '../server/handler/step.ts'
import { ANSWERS, CALL, LEADERSHIP, MORE, OPENED, type Group, type Item, readItems } from '../server/items.ts'
import type { Check } from '../server/check.ts'
import type { Client } from '../client/src/client.ts'
import type { Resource } from '../client/src/opens.ts'
import { type Rows, depthOf } from '../client/src/shape.ts'
import { KEYS } from '../client/src/opening.ts'
import type { MakeClient } from '../server/main.ts'
import type { Stream } from '../client/src/stream.ts'
import type { Ack, Handle } from '../client/src/handle.ts'
import { Reader, Writer, sameBytes as same } from '../client/src/codec/num.ts'
import { DONE, NO_SUCH_METHOD, RULE_TIMEOUT } from '../client/src/codec/code.ts'
import { type Answer } from '../client/src/codec/answer.ts'
import { putAnswer } from '../client/test/server-half.ts'
import { type Ask, encodeAskCall, encodeAskItem, putAsk, readAsk } from '../client/src/codec/ask.ts'
import { ASK, beginFrame, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { Unread } from '../client/src/unread.ts'
import { install, mono, uninstall } from '../client/src/world.ts'
import { readCall } from './bytes.ts'
import { CALL_KINDS, type LineRecord, type SeedTrace, type ServerTrace, TAPE, calledOf, entriesOf, events, isInput, layout, lineView } from './tape.ts'
import { type RunInfo, type Sim, type Threads, PROJECT } from './wasm.ts'
import { type At, OWN, methodTable, sendWrite } from './server-app.ts'
import { worldCheck } from './checked.ts'
import { LifeGiven, RunGiven } from './given.ts'
import { NOTES } from '../server/test/notes.ts'
import { WORD, readRootEnd } from '../server/test/entries.ts'
import { type Asked, questions, saidTo } from '../server/test/asks.ts'

/** Call 1's verb for a root call's end. */
const END = 0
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
const watched = (at: At, v: unknown): Handle<Ack> => {
  const h = sendWrite(at, v)
  h.then(() => {}, () => {})
  return h
}
export const worldTables: Tables = (name) => (name === OWN
  ? methodTable(watched, watched, async (at, _ack, o) => { await at.get({ version: true, ...o }) }) as unknown as Readonly<Record<string, Handler>>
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
  /** The check each resource was opened with, or null (`checked`). */
  readonly check: Check | null
}

/** What calls were held to: the recorded ends of root calls, own asks, and questions. */
export interface Held { ends: number, asks: number, questions: number }
const nothing = (): Held => ({ ends: 0, asks: 0, questions: 0 })

/** One call's replay: where it ran, what it was, its first difference or null, and what it was held to. */
export interface CallOne { readonly server: number, readonly life: number, readonly link: number, readonly ask: number, readonly what: string, readonly differs: string | null, readonly held: Readonly<Held> }

/** What a seed's calls came to: the first difference the walk met, named, or null when every call replays the same; and each call, life by life. */
export interface CallsResult { readonly red: string | null, readonly calls: readonly CallOne[] }

/** `parts`, one after another. */
const joined = (parts: readonly Uint8Array[]): Uint8Array => {
  const w = new Writer(64)
  for (const p of parts) w.raw(p)
  return w.copy()
}

/** One macrotask: every microtask queued before it runs first, as the runner waits before `finish()`. */
const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

const groupKey = (g: Group): string => `${Array.from(g.id, (b) => b.toString(16).padStart(2, '0')).join('')}:${g.group}`

/** Where two questions of one call part. */
const questionDiffers = (g: Asked, w: Asked): string => {
  if (g.first !== w.first) return 'whether its try begins'
  if (!isDeepStrictEqual(g.end, w.end)) return 'its end'
  for (let k = 0; k < Math.max(g.writes.length, w.writes.length); k++) if (!isDeepStrictEqual(g.writes[k], w.writes[k])) return `its write ${k + 1}`
  return isDeepStrictEqual(g.reads, w.reads) ? 'its bytes' : 'its reads'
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
interface Res { name: string, rows: Rows, id: Uint8Array | null, layout: readonly { first: number, len: number, group: number }[] }

/** One call replayed. */
class Replayed {
  readonly name: string
  readonly rows: Rows
  readonly link: number
  readonly ask: number
  readonly what: string
  /** What its run was given by itself, and its reads. */
  readonly given: RunGiven
  /** Its run, a root call's; or its step, and the group it acts in. */
  run: Run | null = null
  step: Step | null = null
  group: Group | null = null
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
  /** Its first difference, or null. */
  differs: string | null = null
  readonly held = nothing()

  constructor(name: string, link: number, ask: number, what: string, given: (differ: (what: string) => void) => RunGiven, differ: (c: Replayed, what: string) => void, rows: Rows) {
    this.name = name
    this.rows = rows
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
  let red: string | null = null
  let lastTick = 0, now = 0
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
      // Made as the life's client stood: on the step's clock, and its span the life's.
      c.client = feed.draws(fill(), () => feed.makeClient({ line: true, wake: () => { c.drain = true }, fault: (_l, e) => { throw e }, clock: () => now, print: () => {} }))
      c.resource = c.client.resource(c.name, ['line'], [], KEYS, c.rows)
      drained(c)
      c.drain = false
      for (const name of [...c.hints.keys()]) teach(c, name)
    }
    const client = c.client
    c.resource = client.resource(c.name, ['line'], [], KEYS, c.rows)
    return { client, resource: c.resource, stream: (): Stream => client.stream(c.stream = c.given.stream(), false) }
  }

  const item = (it: Item): void => {
    switch (it.kind) {
      case LEADERSHIP: {
        leads.set(groupKey(it.group), { leads: it.gained, term: it.term })
        const key = groupKey(it.group)
        for (const { step, group } of calls) if (step !== null && group !== null && groupKey(group) === key && (!it.gained || it.term > step.at.term)) step.lose()
        return
      }
      case OPENED: {
        const r = byNumber.get(it.number)
        if (r === undefined) throw new Error(`resource ${it.number} opened, which the life never opened`)
        r.id = it.id.slice()
        r.layout = it.layout
        r.rows = it.holds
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
        const c = new Replayed(r.name, it.link, ask.ask, `${call.method} on ${[r.name, ...ask.rows, ...ask.path].join('.')}`,
          (said) => new RunGiven(told, told.notes(it.link, ask.ask), number as number, r.name, r.rows, groupOf, said), differ, r.rows)
        const key = `${it.link}:${ask.ask}`
        if (byCall.has(key)) throw new Error(`call ${ask.ask} on link ${it.link} came up twice`)
        byCall.set(key, c)
        calls.push(c)
        const handler = feed.tables(r.name)?.[call.method]
        const path = [...ask.rows, ...ask.path]
        const at = { link: it.link, ask: ask.ask, name: r.name, depth: depthOf(r.rows), given: c.given, print: () => {} }
        const [on] = ask.rows
        if (on !== undefined) {
          const group = groupOf(slotOfStep(on))
          c.group = { id, group }
          const lead = leads.get(groupKey(c.group))
          if (lead === undefined || !lead.leads) throw new Error(`call ${ask.ask} on link ${it.link} to group ${group}, which the life does not lead`)
          // Its handler is called at its first question: its line's turn shows nowhere before that.
          c.step = new Step({ ...at, number: number as number, group, term: lead.term, check: feed.check }, handler, call.arg, path, () => {})
          if (handler === undefined) c.step.deny(NO_SUCH_METHOD, call.method)
          return
        }
        const place: Place = { ...at, own: () => own(c), copy: () => c.given.copy(), unread }
        c.run = new Run(place)
        if (handler === undefined) c.run.deny(NO_SUCH_METHOD, call.method)
        else c.run.start(handler, call.arg, path)
        return
      }
      case ANSWERS: {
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

  /** A call 10: each question against the one its call has, and what was said to it. */
  const asks = async (body: Uint8Array, said: Uint8Array): Promise<void> => {
    const r = new Reader(body)
    r.varint()
    r.u16()
    r.varint()
    const all = questions(body.subarray(r.at)).map((q) => {
      const c = byCall.get(`${q.link}:${q.ask}`), step = c?.step
      if (c === undefined || step === undefined || step === null) throw new Error(`a question of call ${q.ask} on link ${q.link}, no step the life took`)
      return { q, c, step }
    })
    for (const { step } of all) if (!step.over) step.start()
    // Each handler goes as far as it can.
    await macrotask()
    const saids = saidTo(said, all.map(({ q }) => q))
    for (let k = 0; k < all.length;) {
      const { q, c, step } = all[k] as typeof all[number], from = k++
      // The two that read a step's rows for its resource's check, one behind the other (server/handler/step.ts).
      while (all[k]?.c === c) k++
      if (c.differs !== null) continue
      const n = ++c.held.questions
      // What waits for something outside is ended by the main thread, which shows only so.
      if (!step.over && !step.asks && q.end?.code === RULE_TIMEOUT) step.waited()
      if (step.over || !step.asks) {
        differ(c, `question ${n}: none where the run asked one`)
        continue
      }
      const w = new Writer(64)
      step.put(w, q.behind)
      const mine = questions(w.bytes()), theirs = all.slice(from, k).map((x) => x.q)
      const at = theirs.findIndex((x, i) => mine[i] === undefined || !same(x.bytes, (mine[i] as Asked).bytes))
      if (at >= 0 || mine.length !== theirs.length) differ(c, `question ${n}: ${at < 0 || mine[at] === undefined ? `${mine.length} together where the run asked ${theirs.length}` : questionDiffers(mine[at], theirs[at] as Asked)}`)
      else step.said(new Reader(joined(saids.slice(from, k))))
    }
  }

  /** A step's end: each run's end against the recorded one, then each call's client ticked and drained. */
  const finish = (hand: Uint8Array | null): void => {
    const entries = hand === null ? [] : [...entriesOf(hand)]
    const recAsks: LifeAsk[] = []
    const runs: { link: number, ask: number, body: Uint8Array }[] = []
    for (const x of entries) {
      if (x.verb === ASK) {
        const a = readAsk(x.flags, x.body)
        const l = { ask: a, message: x.message }
        lifeAsks.set(a.ask, l)
        recAsks.push(l)
        continue
      }
      if (x.verb === NOTES || x.verb === WORD) continue
      if (x.verb !== END) throw new Error(`call 1: an entry of verb ${x.verb}`)
      const k = readRootEnd(x.body)
      runs.push({ link: k.link, ask: k.ask, body: x.body })
      if ((byCall.get(`${k.link}:${k.ask}`)?.run ?? null) === null) throw new Error(`an end of call ${k.ask} on link ${k.link}, no root call the life ran`)
    }
    for (const c of calls) {
      if (c.run === null) continue
      const got = c.run.handIn()
      if (c.differs !== null) continue
      const want = runs.find((x) => x.link === c.link && x.ask === c.ask)?.body
      if (want !== undefined) c.held.ends++
      if (got === null && want !== undefined) differ(c, 'its end: none where the run made one')
      else if (got !== null && want === undefined) differ(c, 'its end: one the run did not make')
      else if (got !== null && want !== undefined && !same(got, want)) differ(c, 'its end')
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
      c.held.asks += want.length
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
  }

  const begin = async (p: Phase): Promise<void> => {
    // What the last step's finish settled runs before the next step, as between the runner's steps.
    await macrotask()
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
    if (ev.kind === TAPE.step) {
      await asks(ev.body, rec.bytes as Uint8Array)
      continue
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
        byNumber.set(rec.line, { name, rows: true, id: null, layout: [] })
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
          x.run?.close()
          x.step?.lose()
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
    // A step still behind another's in its line was given nothing the walk can show. One that has a
    // question here waited for the main thread's next step, which its life did not live to take.
    if (c.step?.started === false) continue
    const more = c.given.left()
    if (more !== null) differ(c, more)
  }
  return { red, calls: calls.map(({ link, ask, what, differs, held }) => ({ server, life, link, ask, what, differs, held })) }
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

const add = (to: Held, { ends, asks, questions }: Readonly<Held>): Held => {
  to.ends += ends
  to.asks += asks
  to.questions += questions
  return to
}

/** What some calls were held to, together. */
export const heldOf = (calls: readonly CallOne[]): Held => calls.reduce((n, c) => add(n, c.held), nothing())

/** What calls were held to, in words. */
export const heldText = ({ ends, questions, asks }: Readonly<Held>): string => `${ends} ends, ${questions} questions, ${asks} own asks`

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
    return await replayCalls({ sim, draws, tables: worldTables, check: trace.run?.config === 'checked' ? worldCheck : null, makeClient: (o) => new Client({ ...o, project: PROJECT }) }, trace)
  } finally {
    uninstall()
  }
}

/** The call replay's counts over a run's seeds, for its line on the error stream. */
export interface CallCounts extends Held { seeds: number, calls: number, ms: number }

/**
 * The `call-replay` monitor in the runner: each seed's calls replayed at its end, counted. Gives
 * the red text, or null; a walk that cannot go on gives why.
 */
export class CallReplay {
  readonly counts: CallCounts = { seeds: 0, calls: 0, ms: 0, ...nothing() }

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
    c.calls += r.calls.length
    add(c, heldOf(r.calls))
    c.ms += performance.now() - t0
    return r.red
  }
}

/** The replay's line, on the error stream: a configuration's calls replayed a seed, and their time. */
export const callsLine = (config: string, c: CallCounts): string => {
  const per = (k: keyof CallCounts): string => (c.seeds === 0 ? '0' : (c[k] / c.seeds).toFixed(1))
  return `call-replay ${config}: ${c.seeds} seeds; a seed: ${per('calls')} calls, ${per('ends')} ends, ${per('questions')} questions, ${per('asks')} own asks, ${per('ms')} ms (provisional)\n`
}
