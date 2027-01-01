// Call 10's questions read back (SHAPES 10.2), for tests and the world alone, each as strictly as
// Node reads it; and a small stand-in for a slot leader, which judges them over rows of its own.
import type { Look, Of } from '../handler/ask.ts'
import { READ, SAID } from '../handler/ask.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { type Step, putSteps, readSteps } from '../../client/src/codec/change.ts'
import { type AskWrite, readAskWrite } from '../../client/src/codec/ask.ts'
import { putValue, readValue } from '../../client/src/codec/value.ts'
import { CONFLICT, codeName } from '../../client/src/codec/code.ts'
import { putPosition, readPosition } from '../../client/src/codec/version.ts'

/** A question, read. */
export interface Asked extends Of {
  readonly first: boolean
  readonly behind: boolean
  /** Null for a look. */
  readonly end: { readonly code: number, readonly value: unknown } | null
  readonly writes: readonly AskWrite[]
  readonly reads: readonly Look[]
  /** Its bytes. */
  readonly bytes: Uint8Array
}

const many = <T>(r: Reader, one: () => T): T[] => {
  const out: T[] = []
  for (let left = r.varint(); left > 0; left--) out.push(one())
  return out
}

/** The questions in `b`, to its end. */
export const questions = (b: Uint8Array): Asked[] => {
  const r = new Reader(b)
  const out: Asked[] = []
  while (!r.done()) {
    const from = r.at
    const flags = r.u8()
    if (flags > 7) throw new Error(`a question of flags ${flags} (BadHand)`)
    const link = r.u32(), ask = r.varint()
    let end: Asked['end'] = null
    if ((flags & 1) !== 0) {
      const code = r.u8()
      if (code !== 0 && codeName(code) === null) throw new Error(`an end of code ${code}, which SHAPES 11.7 does not name (BadHand)`)
      end = { code, value: readValue(r) }
    }
    const writes = many(r, () => readAskWrite(r))
    if (writes.some((w) => w.marked === true)) throw new Error('a step\'s write that is marked (BadMark)')
    if (writes.some((w) => w.tie === true)) throw new Error('a step\'s write that is tied to a session (BadKind)')
    if (writes.length > 0 && end !== null && end.code !== 0) throw new Error(`a write beside a refusal of code ${end.code} (BadHand)`)
    const reads = end !== null ? [] : many(r, (): Look => {
      const form = r.u8()
      if (form > 2) throw new Error(`a read of form ${form} (BadHand)`)
      const key = readSteps(r), path = form === 2 ? readSteps(r) : []
      if (key.length === 0 || form === 2 && path.length === 0) throw new Error('a read of a key or a place of no step (BadHand)')
      return { room: form === 1, key, path }
    })
    out.push({ link, ask, first: (flags & 2) !== 0, behind: (flags & 4) !== 0, end, writes, reads, bytes: b.slice(from, r.at) })
  }
  return out
}

/** What call 10 said to each of `asked`, its bytes, read as strictly as the questions are. */
export const saidTo = (b: Uint8Array, asked: readonly Asked[]): Uint8Array[] => {
  const r = new Reader(b)
  const row = (path: readonly Step[]): void => {
    const kind = r.u8()
    if (kind > READ.wrote) throw new Error(`a row read of kind ${kind}`)
    if (kind === READ.row) readPosition(r)
    if (kind === READ.gone) return
    if (path.length > 0 && r.varint() > path.length) throw new Error('more steps left than the path has')
    readValue(r)
  }
  const out = asked.map((q) => {
    const from = r.at, what = r.u8()
    if (what === SAID.stands) {
      for (const _ of q.writes) readValue(r)
      for (const { room, path } of q.reads) {
        if (room) many(r, () => { readSteps(r); row([]) })
        else row(path)
      }
    } else if (what === SAID.refused) {
      r.varint()
      r.u8()
      if (r.u8() !== 0) readPosition(r)
    } else if (what === SAID.short) r.varint()
    else if (what > SAID.short) throw new Error(`${what} said to a question`)
    return b.slice(from, r.at)
  })
  if (!r.done()) throw new Error(`bytes after what was said to ${asked.length} questions`)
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
