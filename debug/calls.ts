// What `run` and `save` of `fero debug` answer (debug/DESIGN.md 2.4), as plain values; and the
// words of a saved call, which is one entry with no servers' folders behind it.
import type { Step } from '../client/src/codec/change.ts'
import { type From, type RowsAt, keep, rerun } from './again.ts'
import { type Call, hasEnd } from './cut.ts'
import { fileIn } from './file.ts'
import { valuesOf } from './hide.ts'
import { NotHere } from './log.ts'
import { type Saved, savedIn } from './saved.ts'
import { type Did, didOf, stepsOf } from './tries.ts'
import type { Entry, List, Row, Story, Which } from './words.ts'

/** What the app's code did that is no part of its call. */
interface Beside {
  /** What it tried to reach outside, each of which was stopped. */
  readonly reached: readonly string[]
  /** What it threw where nothing caught it, with its place, which ends a server; null for nothing. */
  readonly threw: string | null
}

/** A call run again. */
export interface Ran extends Beside {
  /** Whether it did all it did then; `differs` says what it first does another way. */
  readonly same: boolean
  readonly differs: string | null
  readonly then: Did
  /** What it comes to now; null where it is the same. */
  readonly now: Did | null
  /** False where two runs differ: it reads the clock or draws a number by itself. */
  readonly repeats: boolean
  /** The rows, or places in them, that it reads now and did not then, and that nothing here knows: it was told they are not there. */
  readonly lacks: readonly (readonly Step[])[]
  /** What the app's code printed: as the file was loaded, and in the run that is told of. */
  readonly printed: string
}

/** A call as a file keeps it. */
export interface Kept extends Beside {
  /** The file's text. */
  readonly text: string
  /** Every value it holds, by name: a field's own, `arg` or `value` for one that is none, `row` for a step of a row's key. */
  readonly values: Readonly<Record<string, readonly unknown[]>>
  /** Whether it does the same run again from the file, a hidden value and all; `differs` says what it first does another way. Null where it was kept with other code than it ran with. */
  readonly same: boolean | null
  readonly differs: string | null
}

/** Runs `call`, which is at `from`, with what the app's `file` gives its table. */
export const ranOf = async (call: Call, from: From, file: string, rowsAt?: RowsAt): Promise<Ran> => {
  const { differs, now, ...rest } = await rerun(from, hasEnd(call), file, rowsAt)
  return { same: differs === null, differs: differs?.what ?? null, then: didOf(call), now: now && didOf(now), ...rest }
}

export const keptOf = async (from: From, file: string, hide: readonly string[] = []): Promise<Kept> => {
  const { text, differs, ...rest } = await keep(from, file, hide)
  return { text, values: Object.fromEntries(valuesOf(fileIn(text))), differs: differs?.what ?? null, ...rest }
}

/** A debugger on one saved call. */
export class Case {
  readonly #text: string
  readonly #call: Saved
  readonly #entry: Entry

  constructor(text: string) {
    this.#text = text
    const c = this.#call = savedIn(text), { made, ...did } = didOf(c)
    this.#entry = {
      ...did, at: `${c.table}/case`, time: c.turns[0]?.time ?? 0, table: c.table, row: c.on, by: null, within: null, call: { method: c.method, arg: c.arg }, op: null, if: null,
      end: !hasEnd(c) ? 'gone' : did.code === null ? 'done' : 'refused', version: null,
    }
  }

  more(): void {}

  list(_which: Which = {}): List { return { entries: [this.#entry], recorded: null } }

  show(at: string): Story {
    const entry = this.#is(at), { code, reason, returned } = entry
    const end = hasEnd(this.#call) ? [{ what: 'ended' as const, server: null, time: null, code, reason, returned }] : []
    return { entry, lacks: null, steps: [...stepsOf(this.#call, null), ...end] }
  }

  row(at: string): Row { throw new NotHere(`${this.#is(at).at} is one call, and holds no history of a row`) }

  run(at: string, file: string): Promise<Ran> { this.#is(at); return ranOf(this.#call, this.#text, file) }

  save(at: string, file: string, hide?: readonly string[]): Promise<Kept> { this.#is(at); return keptOf(this.#text, file, hide) }

  watch(): AsyncGenerator<Entry> { throw new NotHere('a saved call has no more entries to come') }

  close(): void {}

  #is(at: string): Entry {
    if (at !== this.#entry.at) throw new NotHere(`there is no entry ${at} in this file, which holds ${this.#entry.at}`)
    return this.#entry
  }
}
