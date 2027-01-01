// For tests and the world alone: call 10's questions (debug/questions.ts) with their bytes, and a small stand-in for a slot leader, which judges them over rows of its own.
import { READ, SAID } from '../handler/ask.ts'
import { type Question, readQuestion } from '../../debug/questions.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { type Step, putSteps } from '../../client/src/codec/change.ts'
import type { AskWrite } from '../../client/src/codec/ask.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { CONFLICT } from '../../client/src/codec/code.ts'
import { putPosition } from '../../client/src/codec/version.ts'

/** A question, and its bytes. */
export interface Asked extends Question { readonly bytes: Uint8Array }

/** The questions in `b`, to its end. */
export const questions = (b: Uint8Array): Asked[] => {
  const r = new Reader(b), out: Asked[] = []
  while (!r.done()) {
    const from = r.at
    out.push({ ...readQuestion(r), bytes: b.slice(from, r.at) })
  }
  return out
}

interface Kept { value: unknown, seq: number }

/** What `path` reaches in `row` through objects and arrays alone, and how many of its last steps are left. */
const reach = (row: unknown, path: readonly Step[]): { left: number, value: unknown } => {
  let value = row
  for (const [at, step] of path.entries()) {
    const list = Array.isArray(value)
    if (value === null || typeof value !== 'object' || value instanceof Uint8Array || list && !/^(0|[1-9]\d{0,8})$/.test(String(step))) return { left: path.length - at, value }
    if (!Object.hasOwn(value, step)) return { left: 0, value: undefined }
    value = (value as Record<string, unknown>)[String(step)]
  }
  return { left: 0, value }
}

/** One group's rows and its steps: enough of a slot leader to say what SHAPES 10.2 draws. */
export class Judge {
  readonly rows = new Map<string, Kept>()
  /** The questions of each call 10, in order. */
  readonly calls: Asked[][] = []
  /** Each step that looked: its partition, and whether a record has joined it since. */
  readonly #watch = new Map<string, { readonly on: Step, moved: boolean }>()
  #seq = 0
  /** What it says to a question in its rows' stead, or null for its own answer. */
  instead: (q: Asked) => Uint8Array | null = () => null

  /** Another writer's set of a row, `undefined` for a remove. */
  put(key: readonly Step[], value: unknown): void { this.#join(key, value) }

  #join(key: readonly Step[], value: unknown): void {
    const k = JSON.stringify(key)
    if (value === undefined) this.rows.delete(k)
    else this.rows.set(k, { value, seq: ++this.#seq })
    for (const w of this.#watch.values()) if (w.on === key[0]) w.moved = true
  }

  /** The row `k` after `w`, or why it is refused. */
  #after({ change, guard, op }: AskWrite, had: Kept | undefined): { value: unknown, result: unknown } | { code: number, seq: number | null } {
    const [field] = change.path
    const is = field === undefined ? had?.value : (had?.value as Record<string, unknown> | undefined)?.[field]
    const no = guard.kind === 'absent' ? is !== undefined : guard.kind === 'present' ? is === undefined
      : guard.kind === 'version' ? had?.seq !== guard.version.seq : false
    if (no) return { code: CONFLICT, seq: had?.seq ?? null }
    const adds = op?.kind === 'add' || op?.kind === 'bounded'
    const value = change.type === 'remove' ? undefined : adds ? (is as number) + (change.value as number) : op?.kind === 'merge' ? { ...is as object, ...change.value as object } : change.value
    return { value: field === undefined ? value : { ...had?.value as object, [field]: value }, result: adds ? value : undefined }
  }

  #judge(q: Asked, w: Writer): boolean {
    const of = `${q.link}:${q.ask}`
    const on = q.writes[0]?.change.rows[0] ?? q.reads[0]?.key[0] ?? this.#watch.get(of)?.on ?? ''
    const had = this.#watch.get(of)
    if (!q.first && had?.moved === true) {
      w.u8(SAID.clash)
      return false
    }
    if (q.first) this.#watch.set(of, { on, moved: false })
    const made = new Map<string, unknown>(), results: unknown[] = []
    for (const [at, x] of q.writes.entries()) {
      const k = JSON.stringify(x.change.rows), was = this.rows.get(k)
      const now = made.has(k) ? (made.get(k) === undefined ? undefined : { value: made.get(k), seq: 0 }) : was
      const got = this.#after(x, now)
      if ('code' in got) {
        w.u8(SAID.refused)
        w.varint(at)
        w.u8(got.code)
        w.u8(got.seq === null ? 0 : 1)
        if (got.seq !== null) putPosition(w, 0, got.seq)
        return false
      }
      made.set(k, got.value)
      results.push(got.result)
    }
    w.u8(SAID.stands)
    for (const x of results) putValue(w, x)
    if (q.end !== null) {
      this.#watch.delete(of)
      for (const [k, value] of made) this.#join(JSON.parse(k) as Step[], value)
      return true
    }
    const row = (k: string, path: readonly Step[]): void => {
      const is = made.has(k) ? { value: made.get(k), seq: null } : this.rows.get(k)
      if (is?.value === undefined) { w.u8(READ.gone); return }
      w.u8(is.seq === null ? READ.wrote : READ.row)
      if (is.seq !== null) putPosition(w, 0, is.seq)
      if (path.length === 0) { putValue(w, is.value); return }
      const { left, value } = reach(is.value, path)
      w.varint(left)
      putValue(w, value)
    }
    for (const { room, key, path } of q.reads) {
      if (!room) {
        row(JSON.stringify(key), path)
        continue
      }
      const all = [...new Set([...this.rows.keys(), ...made.keys()])].filter((k) => (JSON.parse(k) as Step[]).length === key.length + 1 && (JSON.parse(k) as Step[])[0] === key[0] && (made.has(k) ? made.get(k) : this.rows.get(k)) !== undefined)
      w.varint(all.length)
      for (const k of all) { putSteps(w, JSON.parse(k) as Step[]); row(k, []) }
    }
    return true
  }

  /** What is said to a call 10's questions. */
  said(b: Uint8Array): Uint8Array {
    const all = questions(b)
    this.calls.push(all)
    const w = new Writer(64)
    let stood = true
    for (const q of all) {
      if (q.behind && !stood) {
        w.u8(SAID.skipped)
        continue
      }
      const instead = this.instead(q)
      if (instead === null) stood = this.#judge(q, w)
      else {
        w.raw(instead)
        // One whose rows did not fit was judged, and stood.
        stood = instead[0] === SAID.stands || instead[0] === SAID.short
      }
    }
    return w.copy()
  }
}
