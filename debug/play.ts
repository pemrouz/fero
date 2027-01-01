// One method call run again alone (debug/DESIGN.md 2.4): its handler, as the app's code is now,
// beside a life that is long over. It is the server's own Run or Step, and where it asks things of its
// own, the client's own Client; what reaches them comes from the call as it was cut (cut.ts), step
// by step, and what they do is held to what the call did then, byte for byte. The first thing that
// differs ends it, and is named.
import { isDeepStrictEqual } from 'node:util'
import { type Answer } from '../client/src/codec/answer.ts'
import { type Ask, encodeAskCall, putAsk, putAskItem, putAskWrite, readAsk } from '../client/src/codec/ask.ts'
import { DONE, NO_SUCH_METHOD, BAD_PATH, RULE_TIMEOUT } from '../client/src/codec/code.ts'
import { putValue } from '../client/src/codec/value.ts'
import { ASK, beginFrame, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import { Reader, Writer, sameBytes } from '../client/src/codec/num.ts'
import type { Client } from '../client/src/client.ts'
import { KEYS } from '../client/src/opening.ts'
import type { Resource } from '../client/src/opens.ts'
import { depthOf } from '../client/src/shape.ts'
import type { Stream } from '../client/src/stream.ts'
import { Unread } from '../client/src/unread.ts'
import type { Check } from '../server/check.ts'
import { putQuestion } from '../server/handler/ask.ts'
import type { Given } from '../server/handler/given.ts'
import { type Methods, fits, namesOf } from '../server/handler/methods.ts'
import { Copy } from '../server/handler/reads.ts'
import { type Own, Run } from '../server/handler/run.ts'
import { Step } from '../server/handler/step.ts'
import { Room } from '../server/rows.ts'
import { putAnswer } from './answer.ts'
import { type Call, type Cut, type Did, SOME_STREAM, type Turn, bare, plainAsk, plainEnd } from './cut.ts'
import { type Given as Gave, type RootEnd, readRootEnd } from './entries.ts'
import { type Question, putSaid, readQuestions } from './questions.ts'

/** The app's code for one resource. */
export interface Code { readonly methods: Methods | null, readonly check: Check | null }

/** What a play needs around it. */
export interface Host {
  /** A client on the line alone, its clock `now`, its resend span `span` ms, if any; `wake` asks for a drain. */
  readonly client: (now: () => number, wake: () => void, span: number | null) => Client
  /** How long a handler that waits for something outside fero is given to go on, in turns of 1 ms or more: a process that gets no time meanwhile loses none of them. */
  readonly patience: number
}

/** What a play was held to: its questions, its own asks and its end. */
export interface Held { questions: number, asks: number, ends: number }

/** The first thing that differs, in the words of `show`: its tries, writes, reads, asks and end; the turn it was in; and where that is an act, what the call did then and does now, null for none. */
export interface Difference { readonly turn: Turn, readonly what: string, readonly then: Did | null, readonly now: Did | null }

/** What came of a play: null for all the same, else the first thing that differs. */
export interface Played { readonly differs: Difference | null, readonly held: Readonly<Held> }

/** The first thing that differs, thrown to its play. */
class Differs extends Error {
  readonly then: Did | null
  readonly now: Did | null
  constructor(what: string, then: Did | null = null, now: Did | null = null) {
    super(what)
    this.then = then
    this.now = now
  }
}

const asking = (question: Question | undefined): Did | null => (question === undefined ? null : { kind: 'question', question })
const ending = (end: RootEnd | undefined): Did | null => (end === undefined ? null : { kind: 'end', end })

const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

/** Waits until each microtask has run, and nothing from outside comes meanwhile. */
const drained = (): Promise<void> => new Promise((ok) => { queueMicrotask(() => { process.nextTick(ok) }) })

/** Whether anything of the app's waits for a clock. */
const sleeps = (): boolean => process.getActiveResourcesInfo().includes('Timeout')

/** The longest a handler's own wait is gone through again, in ms. */
const SLEEP = 60_000

/** Waits until each microtask has run and, `host.patience` turns at most, until `done`; and while the app waits for a clock of its own, as long as the call `took` then on top. */
const settle = async (host: Host, took: number, done: () => boolean): Promise<void> => {
  await macrotask()
  for (let n = 0, most = host.patience + Math.min(took, SLEEP); (n < host.patience || n < most && sleeps()) && !done(); n++) await new Promise((ok) => { setTimeout(ok, 1) })
}

const bytesOf = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  put(w)
  return w.copy()
}

/** What its server gave a call by itself, in the order it was given: a handler that asks for anything else differs. */
class Gives implements Given {
  /** Those not given yet. */
  readonly #given: Gave[]
  readonly #differ: (what: string) => void
  constructor(given: readonly Gave[], differ: (what: string) => void) {
    this.#given = [...given]
    this.#differ = differ
  }

  /** The next of its kind: which of two kinds came first is nothing its handler can tell. */
  #next<K extends Gave['kind']>(kind: K, what: string): Extract<Gave, { kind: K }> | null {
    const at = this.#given.findIndex((g) => g.kind === kind)
    if (at >= 0) return this.#given.splice(at, 1)[0] as Extract<Gave, { kind: K }>
    this.#differ(`${what}, which it did not then`)
    return null
  }

  now(): number { return this.#next('time', 'a time it takes from ctx')?.ms ?? 0 }
  id(): Uint8Array { return this.#next('id', 'an id it takes from ctx')?.id ?? new Uint8Array(16) }
  stream(): bigint { return this.#next('stream', 'the stream it makes')?.stream ?? 0n }

  waits(n: number): void {
    const x = this.#next('waits', `read ${n}, which waits`)
    if (x !== null && x.read !== n) this.#differ(`read ${n}, which waits, where read ${x.read} did then`)
  }

  ended(n: number, code: number): void {
    const x = this.#next('ended', `the end of read ${n}`)
    if (x !== null && (x.read !== n || x.code !== code)) this.#differ(`the end of read ${n}, with ${code}, where read ${x.read} ended with ${x.code} then`)
  }

  /** What it was given and never asked for, or null. */
  get left(): string | null {
    const [x] = this.#given
    return x === undefined ? null : `${{ time: 'a time it took from ctx', id: 'an id it took from ctx', stream: 'the stream it made', waits: 'a read that waited', ended: 'the end of a read that waited' }[x.kind]}, which it does not now`
  }
}

/** Questions as they went down. */
const questionBytes = (qs: readonly Question[]): Uint8Array =>
  bytesOf((w) => { for (const q of qs) putQuestion(w, { ...q, end: q.end === null ? null : { code: q.end.code, value: bytesOf((w) => { putValue(w, q.end!.value) }) } }, q.writes.map((x) => bytesOf((w) => { putAskWrite(w, x) })), q.reads) })

/** Where two questions of one call part. */
const questionDiffers = (g: Question, w: Question): string => {
  if (g.first !== w.first) return 'whether it begins again'
  // One that refuses takes its writes back.
  if ((g.end?.code ?? 0) !== (w.end?.code ?? 0)) return 'its end'
  for (let k = 0; k < Math.max(g.writes.length, w.writes.length); k++) if (!isDeepStrictEqual(g.writes[k], w.writes[k])) return `its write ${k + 1}`
  for (const [k, x] of (g.reads.length < w.reads.length ? w : g).reads.entries()) if (!isDeepStrictEqual(g.reads[k], w.reads[k])) return `its read of ${[...x.key, ...x.path].join(' ')}`
  return isDeepStrictEqual(g.end, w.end) ? 'its bytes' : 'its end'
}

/** A call on a row, its questions held to the ones asked then. */
const playStep = async (call: Call, { methods, check }: Code, host: Host, gives: Gives, held: Held, refusal: readonly [number, string] | null, at: (t: Turn) => void): Promise<void> => {
  const s = new Step({ link: call.link, ask: call.ask, number: 0, group: 0, term: 0, name: call.table, depth: depthOf(call.rows), check, given: gives, print: () => {} },
    methods?.[call.method]?.run, call.arg, [...call.on, ...call.path], () => {})
  if (refusal !== null) s.deny(...refusal)
  let asked: readonly Question[] = [], tries = 0
  for (const t of call.turns) {
    at(t)
    if (asked.length > 0) s.said(new Reader(bytesOf((w) => { for (const [i, x] of t.told.entries()) if (x.kind === 'said') putSaid(w, x.said, asked[i] as Question) })))
    else s.start()
    asked = t.did.flatMap((d) => (d.kind === 'question' ? [d.question] : []))
    const [first] = asked
    // None more: it was done, or still behind another's in its line as the recording ends.
    if (first === undefined) return
    held.questions++
    if (first.first) tries++
    const differs = (what: string, then: Did | null, now: Did | null = null): Differs => new Differs(tries > 1 ? `${what}, in try ${tries}` : what, then, now)
    // What waited for something outside was ended by the main thread, which shows only so: it had not come.
    const waited = first.end?.code === RULE_TIMEOUT
    await (waited ? drained() : settle(host, 0, () => s.over || s.asks))
    if (waited && !s.over && !s.asks) s.waited()
    if (s.over || !s.asks) throw differs('that it goes no further', asking(first))
    const mine = bytesOf((w) => { s.put(w, first.behind) })
    if (sameBytes(mine, questionBytes(asked))) continue
    const got = readQuestions(new Reader(mine))
    const i = asked.findIndex((x, i) => got[i] === undefined || !isDeepStrictEqual(got[i], x))
    const then = asking(asked[Math.max(i, 0)]), now = asking(got[i < 0 ? asked.length : i])
    throw differs(i < 0 || got[i] === undefined ? 'how much it asks at once' : questionDiffers(got[i] as Question, asked[i] as Question), then, now)
  }
}

/** A frame of one answer, as the main thread hands it to the client. */
const frameOf = (a: Answer): Uint8Array => bytesOf((w) => {
  beginFrame(w)
  putAnswer(w, a)
  sealFrame(w)
})

/** What two asks of its own part in first. */
const askDiffers = (got: Ask, was: Ask): string => {
  const g = got.numbers, r = was.numbers
  const body = (a: Ask): string => Buffer.from(bodyOf(a)).toString('hex')
  const fields: [string, unknown, unknown][] = [
    ['kind', got.kind, was.kind],
    ['number', g.number, r.number], ['floor', g.floor, r.floor], ['number before', g.before, r.before], ['copy', got.copy, was.copy], ['time left', got.timeLeft, was.timeLeft], ['stage', got.stage, was.stage],
    ['row', JSON.stringify(got.rows), JSON.stringify(was.rows)], ['place in the row', JSON.stringify(got.path), JSON.stringify(was.path)],
    [got.item !== null ? 'write' : 'method or argument', body(got), body(was)],
  ]
  return fields.find(([, a, b]) => a !== b)?.[0] ?? 'bytes'
}
const bodyOf = ({ item, more, call }: Ask): Uint8Array => bytesOf((w) => {
  for (const x of item === null ? [] : [item, ...more ?? []]) putAskItem(w, x)
  if (call !== null) w.raw(encodeAskCall(call).bytes)
})
const askBytes = (a: Ask): Uint8Array => bytesOf((w) => { putAsk(w, a) })

/** A call on the root, its own asks and its end held to those made then. */
const playRun = async (call: Cut, { methods }: Code, host: Host, gives: Gives, held: Held, refusal: readonly [number, string] | null, differ: (what: string) => void, at: (t: Turn) => void): Promise<void> => {
  const { table: name, rows } = call, depth = depthOf(rows)
  let now = call.turns[0]?.time ?? 0, drains = false
  /** How many takes were in, and how many at most before the call was told more, or did what it did next. */
  let takes = { from: 0, to: 0 }
  let client = null as Client | null
  /** Its client's number for each of its own asks, by its call id and its copy. */
  const numbers = new Map<string, number>()
  /** Its reads that wait, by their number: what looks again, and what ends one whose time ran out. */
  const waiting = new Map<number, { look: () => void, late: (() => void) | null }>()
  let late: (() => void) | null = null
  const copy = new Copy({
    name, depth, groupOf: () => 0,
    room: new Room(name, depth, (q, buf) => {
      const got = call.read(takes.from, takes.to, q)
      if (got === undefined) {
        differ('a read of the rows, which it did not make there then')
        throw new Error('a read the run did not make')
      }
      if (got.bytes.length > buf.length) return 0
      takes = { ...takes, from: got.takes }
      buf.set(got.bytes)
      return got.bytes.length
    }),
    seen: () => null,
    point: () => { throw new Error('a call run again asks no point') },
    after: (_ms, fire) => { late = fire; return () => {} },
    replay: {
      waited: (n) => call.given.some((x) => x.kind === 'waits' && x.read === n),
      waits: (n, look) => { waiting.set(n, { look, late }); late = null },
    },
  })
  const drained = (): Ask[] => {
    drains = false
    const d = client?.drain()
    if (d === undefined) return []
    if (d.dial.length > 0 || d.close.length > 0) throw new Error('a call\'s client dialed or closed a link')
    return d.frames.flatMap((f) => readFrame(f.bytes).messages.map((m) => {
      if (m.verb !== ASK) throw new Error(`a call's client sent a message of verb ${m.verb}`)
      return readAsk(m.flags, m.body)
    }))
  }
  const resource = (c: Client): Resource => c.resource(name, ['line'], [], KEYS, rows)
  // What its server's client knew of the resource is the answer to what this one asks first.
  let hint = null as number | null, { learned } = call
  const teach = (): void => {
    if (hint === null || learned === null) return
    client?.deliver(0, frameOf({ check: learned, ask: hint, stage: 0, code: DONE, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, home: null }))
    hint = null
  }
  const own = (): Own => {
    if (client === null) {
      client = host.client(() => now, () => { drains = true }, call.span)
      resource(client)
      for (const a of drained()) if (a.kind === 'hint' && a.check?.name === name) hint = a.ask
      teach()
    }
    const c = client
    return { client: c, resource: resource(c), stream: (): Stream => c.stream(call.plain ? SOME_STREAM : gives.stream(), false) }
  }
  const run = new Run({ link: call.link, ask: call.ask, name, depth, given: gives, print: () => {}, own, copy: () => copy, unread: new Unread(() => now, () => {}) })

  const did: { asks: Ask[], end: Uint8Array | null } = { asks: [], end: null }
  const look = (): void => {
    const end = run.handIn()
    if (end !== null) did.end = end
    client?.tick(now)
    for (const a of drains ? drained() : []) {
      if (a.kind === 'hint') continue
      // A plain call knows one copy of each: whichever its client sent last is the one answered.
      numbers.set(`${a.callId}/${call.plain ? 0 : a.copy}`, a.ask)
      if (!call.plain) did.asks.push(bare(a))
      else if (a.copy === 0) did.asks.push(plainAsk(a))
    }
  }
  for (let i = 0, next = 0; i < call.turns.length; i = next) {
    const t = call.turns[i] as Turn
    at(t)
    const before = i === 0 ? t.time : now
    now = t.time
    // What a busy server handed in some takes later, and what a handler did by its own clock, a plain call did in the turn it was last told something.
    for (next = i + 1; call.plain && call.turns[next]?.told.length === 0;) next++
    const of = call.turns.slice(i, next)
    if (i === 0) {
      takes = { from: t.from, to: t.from }
      if (refusal !== null) run.deny(...refusal)
      else run.start((methods?.[call.method] as Methods[string]).run, call.arg, [...call.on, ...call.path])
    }
    for (const x of t.told) {
      // Its handler may have waited for its own clock before it read.
      if (x.kind === 'ended') await settle(host, now - before, () => waiting.has(x.read))
      // A read out of time ends before the step's takes; all else comes once they are in.
      takes = x.kind === 'ended' && x.code !== 0 ? { from: t.from, to: t.from } : { from: t.takes, to: t.takes }
      if (x.kind === 'learned') {
        learned = x.check
        teach()
      }
      if (x.kind === 'answer') client?.deliver(0, frameOf({ ...x.answer, ask: numbers.get(`${x.to}/${x.copy}`) ?? 0 }))
      if (x.kind !== 'ended') continue
      const w = waiting.get(x.read), end = x.code === 0 ? w?.look : w?.late
      waiting.delete(x.read)
      if (end === undefined || end === null) throw new Differs(`read ${x.read}, which waits no more`)
      end()
    }
    // A handler that waits for its own clock reads as its server takes more.
    takes = { from: t.takes, to: call.turns[next]?.from ?? of.at(-1)?.takes ?? t.takes }
    const acts = of.flatMap((x) => x.did), asks = acts.flatMap((d) => (d.kind === 'ask' ? [d.ask] : []))
    const end = acts.find((d) => d.kind === 'end')?.end
    did.asks = []
    did.end = null
    const { time: last } = of.at(-1) as Turn
    await settle(host, last - before, () => {
      look()
      // Time goes on to the last of them, for an ask of its whose time runs out.
      now = last
      return did.asks.length >= asks.length && (end === undefined || did.end !== null)
    })
    look()
    held.asks += asks.length
    for (let k = 0; k < Math.max(did.asks.length, asks.length); k++) {
      const g = did.asks[k], w = asks[k]
      if (g === undefined) throw new Differs(`ask ${(w as Ask).callId}, which it does not make now`, { kind: 'ask', ask: w as Ask })
      if (w === undefined) throw new Differs(`ask ${g.callId}, which it did not make then`, null, { kind: 'ask', ask: g })
      if (!sameBytes(askBytes(g), askBytes(w))) throw new Differs(`the ${askDiffers(g, w)} of ask ${w.callId}`, { kind: 'ask', ask: w }, { kind: 'ask', ask: g })
    }
    if (end !== undefined) held.ends++
    const got = did.end === null ? undefined : call.plain ? plainEnd(readRootEnd(did.end)) : readRootEnd(did.end)
    if (isDeepStrictEqual(got, end)) continue
    throw new Differs(got === undefined ? 'its end, which it does not come to now' : end === undefined ? 'its end, which it did not come to there then' : 'its end', ending(end), ending(got))
  }
}

/** Runs `call` again with `code`, up to the first thing that differs. */
export const play = async (call: Cut, code: Code, host: Host): Promise<Played> => {
  const held: Held = { questions: 0, asks: 0, ends: 0 }
  let turn = call.turns[0] as Turn, first: string | null = null
  const differ = (what: string): void => { first ??= what }
  const at = (t: Turn): void => {
    if (first !== null) throw new Differs(first)
    turn = t
  }
  const gives = new Gives(call.given, differ)
  const method = code.methods?.[call.method]
  const refusal = method === undefined ? [NO_SUCH_METHOD, namesOf(code.methods)] as const
    : fits(method, call.on.length, call.path.length, depthOf(call.rows)) ? null : [BAD_PATH, method.at] as const
  try {
    if (call.on.length > 0) await playStep(call, code, host, gives, held, refusal, at)
    else await playRun(call, code, host, gives, held, refusal, differ, at)
    at(turn)
    if (gives.left !== null) throw new Differs(gives.left)
  } catch (e) {
    if (!(e instanceof Differs)) throw e
    // What it asked that it was not given comes before what came of that.
    return { differs: first === null ? { turn, what: e.message, then: e.then, now: e.now } : { turn, what: first, then: null, now: null }, held }
  }
  return { differs: null, held }
}
