// A seed's history (client DESIGN 5.2; 2.16 pick 5): what each world client's app did and was
// told, in the order the world's steps made it, for the client's monitors at the seed's end and,
// with `--history <dir>`, as JSON lines.
//
// A line is `{ process, type, f, key, value, version, stream, slot, number, at }`: `process` the
// client's endpoint, `key` the row, `at` the world's tick. A write is `invoke` when its handle
// is made, with its attempt's stream (16 hex digits), slot and number, `value` the value set and
// `version` its guard's; `f` is `remove` for a remove (`churn`, value null), `cas` with a guard,
// else `write`. Then `ok` with its version, or
// `fail` (outcome `refused`) or `info` (outcome `unknown`) with the code, when the app's
// reaction reads it. A read is `f: 'read'`, its `ok` with the value; a fresh one is `f: 'fresh'`
// (`reads`), its `ok` with its version too. A callback is `{ process,
// type: 'commit', positions, at }`, `positions` what its run moved: its row's slot with its epoch
// and sequence, or on a whole link each group's epoch and entry index. The records below keep more than the lines: a callback's rows, diff, time and place.
import { type Parts } from '../client/src/codec/version.ts'
import { Reader } from '../client/src/codec/num.ts'
import { type Place, readCursor } from '../client/src/codec/cursor.ts'
import { fromBase64url } from '../client/src/positions.ts'
import { past } from './log.ts'

/** One write the app made. */
export interface WriteOp {
  readonly process: number
  readonly resource: string
  readonly row: string
  readonly slot: number
  /**
   * The value set, or undefined for a remove (`churn`); on `churn` a row is an object, `{ n }`,
   * and a field write's value is its field's.
   */
  readonly value: unknown
  /** Its field steps, `['n']` for a field write; none, or left out, for a whole row. */
  readonly path?: readonly string[]
  /** Its guard's version, as text, or null with none. */
  readonly guard: string | null
  /** Its attempt's stream and number; null when it was refused at issue and no attempt was made. */
  readonly stream: bigint | null
  readonly number: bigint | null
  readonly invoked: number
  /** What its reaction read: `done` at a version, or a refusal's code and outcome. */
  answer: { done: true, version: Parts, text: string } | { done: false, code: string, outcome: string, reason?: unknown } | null
  answered: number | null
  /** How many reactions ran: one, for M-finish. */
  reactions: number
}

/** One call the app made (client DESIGN 5.2): a method on a row's path, or a root call. */
export interface CallOp {
  readonly process: number
  readonly resource: string
  /** Its path's row, or null for a root call. */
  readonly row: string | null
  /** Its path's slot, or null for a root call. */
  readonly slot: number | null
  readonly method: string
  readonly arg: number
  /** Its attempt's stream, number and call id; null when it was refused at issue and made no attempt. */
  readonly stream: bigint | null
  readonly number: bigint | null
  readonly call: number | null
  readonly invoked: number
  /** What its reaction read: the value of a `done`, or a refusal's code and outcome. */
  answer: { ok: true, value: unknown } | { ok: false, code: string, outcome: string, reason?: unknown } | null
  answered: number | null
  /** How many reactions ran: one, for M-finish. */
  reactions: number
}

/** One read the app made (`get()` on a row). */
export interface ReadOp {
  readonly process: number
  readonly resource: string
  readonly row: string
  readonly slot: number
  readonly invoked: number
  /** The highest version of the row the process had seen when it made the read, or null; for a fresh one, the highest any client had been told `done` at. */
  readonly floor: Parts | null
  /** Whether it is a `get({ fresh: true })` (`reads`). */
  readonly fresh?: boolean
  answer: { ok: true, value: unknown, version?: string } | { ok: false, code: string } | null
  answered: number | null
  reactions: number
}

/** One changed row of a callback's commit, as the app was handed it. */
export interface DiffEntry { readonly type: string, readonly key: string, readonly row: unknown, readonly prev: unknown, readonly version: string | undefined }

/** One callback of a whole link, or of a partition's link. */
export interface CallbackOp {
  readonly process: number
  readonly resource: string
  /** The partition's row, for a partition's link; null for a whole link. */
  readonly part: string | null
  readonly at: number
  readonly first: boolean
  readonly time: number | undefined
  /** The commit's place, read from its cursor. */
  readonly place: Place
  /** The value's rows at the callback, copied. */
  readonly rows: ReadonlyMap<string, unknown>
  readonly diff: readonly DiffEntry[]
}

/** A write told `done` where a link app code holds is over its row, for M-ryw: its version, and the link's place then. */
export interface DoneOp { readonly process: number, readonly resource: string, readonly row: string, readonly at: number, readonly version: Parts, readonly place: Place }

/** A line as JSON takes it: a call's value may be an object a method gave. */
type Line = Record<string, unknown>

/** A row's value in a line: JSON has no NaN, which `base`'s scripted frames write, so it is the text `NaN`. */
const valueOf = (x: unknown): unknown => (typeof x === 'number' && Number.isNaN(x) ? 'NaN' : x === undefined ? null : x)

const hex = (n: bigint): string => n.toString(16).padStart(16, '0')

/** A field write's steps on its line, beside its value; a whole row's line has none. */
const pathOf = (op: WriteOp): { path?: readonly string[] } => (op.path === undefined || op.path.length === 0 ? {} : { path: op.path })

/** A write's `f`: `remove`, else `cas` with a guard, else `write`. */
const fOf = (op: WriteOp): string => (op.value === undefined ? 'remove' : op.guard === null ? 'write' : 'cas')

/** A call's line, in a write's order of fields: its path as the key, the method and argument or its end as the value. */
const callLine = (op: CallOp, type: string, value: unknown, at: number): Line => ({
  process: op.process, type, f: 'call', key: op.row === null ? op.resource : `${op.resource}/${op.row}`, value, version: null,
  stream: op.stream === null ? null : hex(op.stream), slot: op.slot, number: op.number === null ? null : op.number.toString(), at,
})

/** A seed's history: every client's ops, and its lines in order. */
export class History {
  /** The world's tick now: the runner sets it at each outside step. */
  at = 0
  readonly writes: WriteOp[] = []
  readonly reads: ReadOp[] = []
  readonly calls: CallOp[] = []
  readonly callbacks: CallbackOp[] = []
  /** The writes told `done` under client 0's whole link. */
  readonly dones: DoneOp[] = []
  /** The highest version of each row a client was told it was written at. */
  readonly #told = new Map<string, Parts>()
  readonly #lines: Line[] = []
  /**
   * The milliseconds the monitors' reads took inside the seed's loop: each callback's record and
   * each M-ryw cursor read, the client's cursor text included. The drain line gives it apart.
   */
  spent = 0

  /** Runs `fn`, its time added to `spent`. */
  timed<T>(fn: () => T): T {
    const t0 = performance.now()
    try {
      return fn()
    } finally {
      this.spent += performance.now() - t0
    }
  }

  invokeWrite(w: Omit<WriteOp, 'answer' | 'answered' | 'reactions' | 'invoked'>): WriteOp {
    const op: WriteOp = { ...w, invoked: this.at, answer: null, answered: null, reactions: 0 }
    this.writes.push(op)
    this.#lines.push({
      process: op.process, type: 'invoke', f: fOf(op), key: `${op.resource}/${op.row}`, value: valueOf(op.value), ...pathOf(op),
      version: op.guard, stream: op.stream === null ? null : hex(op.stream), slot: op.slot, number: op.number === null ? null : op.number.toString(), at: op.invoked,
    })
    return op
  }

  answerWrite(op: WriteOp, answer: NonNullable<WriteOp['answer']>): void {
    op.reactions++
    if (op.answer !== null) return
    op.answer = answer
    op.answered = this.at
    const base = { process: op.process, f: fOf(op), key: `${op.resource}/${op.row}`, stream: op.stream === null ? null : hex(op.stream), slot: op.slot, number: op.number === null ? null : op.number.toString(), at: this.at }
    if (answer.done) {
      this.#lines.push({ ...base, type: 'ok', value: valueOf(op.value), ...pathOf(op), version: answer.text })
      this.tell(op.resource, op.row, answer.version)
    }
    else this.#lines.push({ ...base, type: answer.outcome === 'unknown' ? 'info' : 'fail', value: answer.code, version: null })
  }

  /** A client is told that `row` was written at `version`: by a write's `done`, or by a method that names it. */
  tell(resource: string, row: string, version: Parts): void {
    const was = this.told(resource, row)
    if (was === null || past(version, was)) this.#told.set(`${resource}/${row}`, version)
  }

  /** The highest version of a row that any client had been told it was written at by now, or null. */
  told(resource: string, row: string): Parts | null { return this.#told.get(`${resource}/${row}`) ?? null }

  invokeCall(c: Omit<CallOp, 'answer' | 'answered' | 'reactions' | 'invoked'>): CallOp {
    const op: CallOp = { ...c, invoked: this.at, answer: null, answered: null, reactions: 0 }
    this.calls.push(op)
    this.#lines.push(callLine(op, 'invoke', [op.method, op.arg], op.invoked))
    return op
  }

  answerCall(op: CallOp, answer: NonNullable<CallOp['answer']>): void {
    op.reactions++
    if (op.answer !== null) return
    op.answer = answer
    op.answered = this.at
    if (answer.ok) this.#lines.push(callLine(op, 'ok', valueOf(answer.value), this.at))
    else this.#lines.push(callLine(op, answer.outcome === 'unknown' ? 'info' : 'fail', answer.code, this.at))
  }

  invokeRead(r: Omit<ReadOp, 'answer' | 'answered' | 'reactions' | 'invoked'>): ReadOp {
    const op: ReadOp = { ...r, invoked: this.at, answer: null, answered: null, reactions: 0 }
    this.reads.push(op)
    this.#lines.push({ process: op.process, type: 'invoke', f: op.fresh === true ? 'fresh' : 'read', key: `${op.resource}/${op.row}`, value: null, version: null, stream: null, slot: op.slot, number: null, at: op.invoked })
    return op
  }

  answerRead(op: ReadOp, answer: NonNullable<ReadOp['answer']>): void {
    op.reactions++
    if (op.answer !== null) return
    op.answer = answer
    op.answered = this.at
    const base = { process: op.process, f: op.fresh === true ? 'fresh' : 'read', key: `${op.resource}/${op.row}`, version: answer.ok ? answer.version ?? null : null, stream: null, slot: op.slot, number: null, at: this.at }
    if (answer.ok) this.#lines.push({ ...base, type: 'ok', value: valueOf(answer.value) })
    else this.#lines.push({ ...base, type: 'fail', value: answer.code })
  }

  /** A callback: its line names what of its place moved since the process's last callback on the resource. */
  callback(c: Omit<CallbackOp, 'at'>): void {
    const op: CallbackOp = { ...c, at: this.at }
    let last: CallbackOp | undefined
    for (let k = this.callbacks.length - 1; k >= 0; k--) {
      const x = this.callbacks[k] as CallbackOp
      if (x.process === op.process && x.resource === op.resource && x.part === op.part) { last = x; break }
    }
    this.callbacks.push(op)
    const parts = (p: Place): readonly object[] => ('slot' in p ? [{ slot: p.slot, ...p.at }] : p.map(({ group, epoch, index }) => ({ group, epoch, index })))
    const was = new Set((last === undefined ? [] : parts(last.place)).map((x) => JSON.stringify(x)))
    const positions = parts(op.place).filter((x) => !was.has(JSON.stringify(x)))
    this.#lines.push({ process: op.process, type: 'commit', positions, at: op.at })
  }

  /** The history as JSON lines. */
  text(): string { return this.#lines.map((l) => JSON.stringify(l)).join('\n') + (this.#lines.length === 0 ? '' : '\n') }
}

/** A cursor's text read as a place (SHAPES 3.3), as strictly as the client reads one: its bytes' one text, and no byte after them. */
export const placeOfCursor = (text: string): Place => {
  const bytes = fromBase64url(text)
  if (bytes === null) throw new Error('a cursor\'s text that is not its bytes\' one base64url form')
  const r = new Reader(bytes)
  const { place } = readCursor(r)
  if (!r.done()) throw new Error('a cursor with bytes after its place')
  return place
}
