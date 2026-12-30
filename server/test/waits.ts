// The rig of the tests of what a handler waits for (waits.test.ts, run-setfn.test.ts): a main thread
// whose line's call 6 a small row store answers (rowstore.ts), its clock, and one step for each
// thing that may come: an own ask's answer, a take of rows, a point's end, time.
import assert from 'node:assert/strict'
import type { Main } from '../main.ts'
import type { Ctx } from '../handler/run.ts'
import { ANSWERS, FRESH } from '../items.ts'
import type { Own } from './hands.ts'
import { type Script, answer, answerItem, aroundMain, freshEnded, settle, take } from './stub.ts'
import { Rows } from './rowstore.ts'
import { answerOwn, call, code, open, step } from './runs.ts'
import { Client } from '../../client/src/client.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { CONFLICT, DONE } from '../../client/src/codec/code.ts'

export interface Lens { get(o?: unknown): Promise<unknown>, set(v: unknown, o?: unknown): PromiseLike<unknown>, remove(): PromiseLike<unknown>, [k: string]: unknown }

/** The lens at `steps` from the root. */
export const at = (ctx: Ctx, ...steps: string[]): Lens => {
  let l = ctx.data as Lens
  for (const s of steps) l = l[s] as Lens
  return l
}
export const root = (ctx: Ctx): Lens => ctx.data as Lens
/** What a read came to: its value, or its error's code. */
export const said = (p: PromiseLike<unknown>): Promise<unknown> => Promise.resolve(p).then((v) => v, code)

/** The rig: the line, the main thread, the copy's rows, the clock, and how a test moves each. */
export class Rig {
  readonly line: Script
  readonly m: Main
  readonly rows = new Rows()
  now = 1_000
  #ask = 0
  /** What the call's first step handed down and asked. */
  first: ReturnType<typeof step> = { hands: [], own: [] }
  constructor(line: Script, m: Main) { this.line = line; this.m = m }

  /** Calls `go` on `P0`, and its first own ask's hints are answered: gives the own asks then made. */
  async start(): Promise<Own[]> {
    await call(this.line, this.m, ++this.#ask, 'go', null)
    this.first = step(this.line, this.m)
    const first = this.first.own
    if (!first.some((o) => o.ask.kind === 'hint')) return first
    await answerOwn(this.line, this.m, first)
    return step(this.line, this.m).own
  }

  /** Answers a write's own ask done at sequence `seq`, or a call's with null and the `places` its run wrote, with no word of any row. */
  async done(o: Own | undefined, seq = 0, places: readonly SlotAt[] | null = null): Promise<void> {
    assert.ok(o !== undefined, 'the own ask was made')
    const more = o.ask.kind === 'call' ? { result: { value: null }, places } : { version: { epoch: 0, seq } }
    await this.turn([ANSWERS, answerItem(0, answer(o.ask.ask, DONE, more))])
  }

  /** Answers a write's own ask `conflict`, the row being at sequence `seq`. */
  async lost(o: Own | undefined, seq: number): Promise<void> {
    assert.ok(o !== undefined, 'the own ask was made')
    await this.turn([ANSWERS, answerItem(0, answer(o.ask.ask, CONFLICT, { current: { epoch: 0, seq } }))])
  }

  /** Answers write `number` of the call's hand-in, done or `conflict` at sequence `seq`, after `changes` came. */
  async handed(number: number, won: boolean, seq: number, ...changes: (readonly [string, unknown])[]): Promise<void> {
    const said = answer(this.#ask, won ? DONE : CONFLICT, won ? { version: { epoch: 0, seq } } : { current: { epoch: 0, seq } })
    await this.turn(...this.rows.items(changes, 'lean'), [ANSWERS, answerItem(9, said, this.#ask, number)])
  }

  /** The step's end: the hand-ins and the own asks made. */
  step(): ReturnType<typeof step> { return step(this.line, this.m) }

  /** The copy takes `changes`, told as to a thread that listens to nothing. */
  async rowsCome(...changes: (readonly [string, unknown])[]): Promise<void> { await this.turn(...this.rows.items(changes, 'lean')) }

  /** Point `n` ends. */
  async point(n: number, reached = true): Promise<void> { await this.turn([FRESH, freshEnded(n, reached)]) }

  async turn(...items: [number, Uint8Array][]): Promise<void> {
    this.m.begin()
    this.line.takes.push(take(...items))
    this.m.turn()
    await settle()
  }

  /** `ms` go by, and a step with no wake. */
  async pass(ms: number): Promise<void> {
    this.now += ms
    this.m.begin()
    await settle()
    this.m.finish()
  }

  get points(): number { return this.line.calls.filter((c) => c.call === 'fresh').length }
  get reads(): number { return this.line.calls.filter((c) => c.call === 'read').length }
}

/** `go` a method, on the rig. */
export const withRig = (go: (ctx: Ctx) => unknown, fn: (x: Rig) => Promise<void>): Promise<void> => {
  let rig: Rig | null = null
  return aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }), now: () => rig?.now ?? 1_000 }, async (line, m) => {
    rig = new Rig(line, m)
    line.answer = (_res, q) => (rig as Rig).rows.answer(q)
    await open(line, m, { go: (_v: unknown, ctx: Ctx) => go(ctx), other: () => null })
    await fn(rig)
  })
}
