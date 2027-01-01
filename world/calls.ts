// The replay of one method call (spec/RECORDER.md 2.8) over a seed's trace: each call a server life
// ran is cut out of it and run again alone, by the debugger's own code (debug/cut.ts, debug/play.ts),
// and held to what it handed down then, byte for byte: each question of a call on a row, and each
// own ask and the end of a call on the root.
//
// For each server life its tapes are replayed, one a kernel thread, through the WASM build's
// `full_replay_views`, which gives what each line call gave the main thread; the line's hub runs again
// over the front's records of the calls where the life has more than one (spec/SHELL.md 2.15). Each
// call gets a fresh handler table. The first difference ends that call's replay and is named; the
// other calls go on.
import type { Client } from '../client/src/client.ts'
import type { MakeClient } from '../server/main.ts'
import type { Check } from '../server/check.ts'
import type { Handler } from '../server/handler/ctx.ts'
import type { Ack, Handle } from '../client/src/handle.ts'
import { install, uninstall } from '../client/src/world.ts'
import { type LineCall, cut } from '../debug/cut.ts'
import { type Held, play } from '../debug/play.ts'
import { CALL_KINDS, type SeedTrace, type ServerTrace, TAPE, calledOf, events, isInput, layout, lineView } from './tape.ts'
import { type RunInfo, type Sim, type Threads, PROJECT } from './wasm.ts'
import { type At, OWN, methodTable, sendWrite } from './server-app.ts'
import { worldCheck } from './checked.ts'

/** What a call's client draws its session's id from, never the run stream's. */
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

const nothing = (): Held => ({ ends: 0, asks: 0, questions: 0 })

/** One call's replay: where it ran, what it was, its first difference or null, and what it was held to. */
export interface CallOne { readonly server: number, readonly life: number, readonly link: number, readonly ask: number, readonly what: string, readonly differs: string | null, readonly held: Readonly<Held> }

/** What a seed's calls came to: the first difference, named, or null when every call replays the same; and each call, life by life. */
export interface CallsResult { readonly red: string | null, readonly calls: readonly CallOne[] }

/**
 * A life's line calls, each with what it gave: on the one tape under `one`; else on the front's, where
 * its records (kind 24) are the calls. Throws where the line view is not the tape's.
 */
const lineOf = (tape: Uint8Array, lines: Uint8Array, threads: Threads): LineCall[] => {
  const recs = lineView(lines), out: LineCall[] = []
  let input = 0, time = 0
  for (const [event, ev] of events(tape).entries()) {
    if (isInput(ev.kind)) input++
    if (ev.kind === TAPE.tick) time = Number(new DataView(ev.body.buffer, ev.body.byteOffset + 8, 8).getBigUint64(0, true))
    const call = threads === 'one' ? CALL_KINDS.has(ev.kind) ? ev : null : ev.kind === TAPE.called ? calledOf(ev.body) : null
    if (call === null || !CALL_KINDS.has(call.kind)) continue
    const rec = recs.next().value
    if (rec === undefined || rec.kind !== call.kind || rec.input !== input) throw new Error(`the line view's record ${out.length + 1} is not event ${event}'s`)
    out.push({ kind: call.kind, body: call.body, gave: rec.line, bytes: rec.bytes, time, input, event })
  }
  return out
}

/** Replays each call of one server life. `tapes` and `ids` are the life's, `journal` the server's. */
const replayLife = async (feed: Feed, by: typeof play, run: RunInfo, server: number, life: number, tapes: Uint8Array[], ids: string, journal: Uint8Array): Promise<CallOne[]> => {
  const views = feed.sim.replayViews(run, server, life, tapes.length, layout({ tapes: [tapes], ids: [ids], journal }))
  if (typeof views === 'string') throw new Error(`server ${server} life ${life}: its tapes do not replay: ${views}`)
  const client = (now: () => number, wake: () => void, span: number | null): Client =>
    feed.draws((into) => {
      const past = (span ?? SPAN_BASE) - SPAN_BASE
      into.set(into.length === 2 ? [past & 0xff, past >> 8] : into.fill(SESSION_BYTE))
    }, () => feed.makeClient({ line: true, wake, fault: (_l, e) => { throw e }, clock: now, print: () => {} }))
  return Promise.all(cut(lineOf(tapes[0] as Uint8Array, views.lines, run.threads)).map(async (call): Promise<CallOne> => {
    const table = feed.tables(call.table)
    const methods = table === null ? null : Object.fromEntries(Object.entries(table).map(([k, run]) => [k, { at: 'any' as const, run }]))
    const { differs, held } = await by(call, { methods, check: feed.check }, { client, patience: 0 })
    const what = `${call.method} on ${[call.table, ...call.on, ...call.path].join('.')}`
    const where = `server ${server} life ${life} call ${call.ask} on link ${call.link} (${what})`
    return { server, life, link: call.link, ask: call.ask, what, held, differs: differs && `${where}: differs at input ${differs.turn.input} (event ${differs.turn.event}): ${differs.what}` }
  }))
}

/** Replays every call of every server life of a seed's trace, each through `by`. */
export const replayCalls = async (feed: Feed, trace: SeedTrace, by = play): Promise<CallsResult> => {
  const run = trace.run
  if (run === undefined) throw new Error('the trace has no run.txt: a replay cannot make its Node')
  const calls: CallOne[] = []
  for (const [s, t] of (trace as ServerTrace[]).entries()) {
    for (const [l, tapes] of t.tapes.entries()) calls.push(...await replayLife(feed, by, run, s, l + 1, tapes, t.ids?.[l] ?? '-', t.journal))
  }
  return { red: calls.find((c) => c.differs !== null)?.differs ?? null, calls }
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
export const replayAlone = async (sim: Sim, trace: SeedTrace, by = play): Promise<CallsResult> => {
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
    return await replayCalls({ sim, draws, tables: worldTables, check: trace.run?.config === 'checked' ? worldCheck : null, makeClient: (o) => new Client({ ...o, project: PROJECT }) }, trace, by)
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
