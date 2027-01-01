// What `run` and `save` of `fero debug` answer (debug/DESIGN.md 2.4), as plain values; and the
// words of a saved call, which is one entry with no servers' folders behind it.
import { type From, type RowsAt, keep, rerun } from './again.ts'
import { type Call, hasEnd } from './cut.ts'
import { fileIn } from './file.ts'
import { valuesOf } from './hide.ts'
import { NotHere } from './log.ts'
import { type Saved, savedIn } from './saved.ts'
import { didOf, stepsOf } from './tries.ts'
import type { Entry, Kept, List, Ran, Row, Story, Which } from './types.ts'

/** Runs `call`, which is at `from`, with what the app's `file` gives its table. */
export const ranOf = async (call: Call, from: From, file: string, rowsAt?: RowsAt): Promise<Ran> => {
  const { differs, now, ...rest } = await rerun(from, hasEnd(call), file, rowsAt), then = didOf(call)
  return { same: differs === null, differs: differs?.what ?? null, then, now: now === null ? then : didOf(now), ...rest }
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
