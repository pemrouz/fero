// The log of a cluster, from one server's folder or several: each group's entries that a commit
// covers, once, whichever copy holds them (Raft's copies agree up to a commit), and the lines in
// them (debug/DESIGN.md 2.3). Nothing is replayed.
import type { Batch } from '../client/src/codec/batch.ts'
import type { Step } from '../client/src/codec/change.ts'
import type { LogRecord } from '../client/src/codec/record.ts'
import { type Folder as Fold, foldIn, ownTally, runWrite } from '../client/src/fold.ts'
import { runtime, store } from '../client/src/data.ts'
import { type Copy, type Folder, batchOf } from './disk.ts'

/** A line's place: its table, its group, its entry's index and its own place in that, from 0. */
export interface Place { readonly table: string, readonly group: number, readonly index: number, readonly k: number }

/** One record of the log. */
export interface Line extends Place {
  /** When its group's leader took it, by that server's clock: milliseconds since 1970. */
  readonly time: number
  /** The leader's term. */
  readonly term: number
  readonly record: LogRecord
}

/** Which lines are asked for. */
export interface Ask {
  readonly table?: string
  /** A row's key, or a room's: each line whose key begins with these steps. */
  readonly row?: readonly Step[]
  /** The newest this many, and not all. */
  readonly last?: number
  /** None a leader took before this time, in milliseconds since 1970. */
  readonly since?: number
}

/** A row right after a line and right before it; undefined where there was none. */
export interface RowAt { readonly row: unknown, readonly prev: unknown }

/** A row as one of its lines left it; or, with no line, as it was before its first, not there. */
export interface Was { readonly line: Line | null, readonly seq: number, readonly row: unknown }

/** What was asked for is not in the folders, or not in the file, that were given. */
export class NotHere extends Error {}

/** How many batches a group keeps. */
const KEPT = 256

/** One group's log, over the copies found of it. */
class Group {
  readonly table: string
  readonly group: number
  readonly copies: Copy[] = []
  /** The last batches read: a line is mostly asked for beside another. */
  readonly #read = new Map<number, Batch>()

  constructor(table: string, group: number) {
    this.table = table
    this.group = group
  }

  get first(): number { return Math.min(...this.copies.filter((c) => c.first > 0).map((c) => c.first)) }
  get last(): number { return Math.max(...this.copies.map((c) => c.last)) }

  /**
   * The batch at `index`, from a copy that holds it; null for an entry of Raft's own, and for a
   * batch just read whose bytes do not hold `text`.
   */
  batch(index: number, text: string | null = null): Batch | null {
    const has = this.#read.get(index)
    if (has !== undefined) return has
    const c = this.copies.find((x) => x.first > 0 && x.first <= index && index <= x.last)
    if (c === undefined) throw new NotHere(`entry ${index} of ${this.table}/${this.group} is in none of these folders`)
    if (c.count(index) === 0) return null
    const bytes = c.bytes(index)
    if (text !== null && !bytes.includes(text)) return null
    const batch = batchOf(bytes)
    if (this.#read.size >= KEPT) this.#read.clear()
    this.#read.set(index, batch)
    return batch
  }
}

/** The steps of a record's key; none for a mark, and for a record this version steps over. */
export const keyOf = (r: LogRecord): readonly Step[] =>
  r.body.kind === 'change' ? r.body.change.rows : r.body.kind === 'outcome' ? r.body.rows : []

export const begins = (key: readonly Step[], row: readonly Step[]): boolean => row.every((s, i) => key[i] === s)

/** Whether a method on a row wrote a record, or the row's `ttl` did: those are in the leader's own stream. */
export const byMethod = (r: LogRecord): boolean => r.body.kind === 'change' && r.body.numbers.stream === 0n
/** Whether a record removes its row. */
export const removesRow = (r: LogRecord): boolean => r.body.kind === 'change' && r.body.change.type === 'remove' && r.body.change.path.length === 0

/** A key's first text, which stands in a record's bytes as it is: a batch without it holds no line of that key. */
const textOf = (key: readonly Step[]): string | null => (key.find((s) => typeof s === 'string') as string | undefined) ?? null

/** One group's lines, walked from either end, a batch at a time. */
class Walk {
  readonly #group: Group
  readonly #by: 1 | -1
  readonly #text: string | null
  #index: number
  /** The batch it stands at, null at the end. */
  batch: Batch | null = null

  /** With `text`, it stops only at a batch whose bytes hold it. */
  constructor(group: Group, by: 1 | -1, text: string | null) {
    this.#group = group
    this.#by = by
    this.#text = text
    this.#index = by === 1 ? group.first - 1 : group.last + 1
    this.step()
  }

  get group(): number { return this.#group.group }
  get table(): string { return this.#group.table }

  step(): void {
    const { first, last } = this.#group
    for (this.batch = null; this.batch === null;) {
      this.#index += this.#by
      if (this.#index < first || this.#index > last) return
      this.batch = this.#group.batch(this.#index, this.#text)
    }
  }

  /** The batch's lines, the way it walks. */
  lines(): Line[] {
    const { head, records } = this.batch as Batch
    const all = records.map((record, k) => ({ table: this.table, group: this.group, index: this.#index, k, time: head.time, term: head.term, record }))
    return this.#by === 1 ? all : all.reverse()
  }
}

/** The row `key` after each of `records`, which are its own, by the client's own fold. */
const foldOf = (key: readonly Step[], records: readonly LogRecord[]): unknown[] => {
  const fault = (e: unknown): void => { throw e }
  const rows = store(runtime(), key.length > 1, fault, false)
  const f: Fold = { store: rows, tally: ownTally(), fault }
  return records.map((r) => {
    if (r.body.kind === 'change') foldIn(f, runWrite(rows, [{ change: r.body.change, version: { epoch: 0, seq: r.seq } }]))
    return rows.row(String(key[0]), key[1] as string)
  })
}

export class Log {
  readonly #folders: readonly Folder[]
  #groups: Group[] = []

  constructor(folders: readonly Folder[]) { this.#folders = folders }

  /** Reads what is new in each folder. */
  more(): void {
    const groups = new Map<string, Group>()
    for (const f of this.#folders) {
      f.more()
      for (const c of f.copies) {
        const at = `${c.table}/${c.group}`
        let g = groups.get(at)
        if (g === undefined) groups.set(at, g = new Group(c.table, c.group))
        g.copies.push(c)
      }
    }
    this.#groups = [...groups.values()].filter((g) => g.copies.some((c) => c.first > 0))
  }

  /** The places, `<index>.<k>`, of the lines methods on a row wrote to this line's row in its tick, and that remove the row or not as it does. */
  among(line: Line): string[] {
    const g = this.#group(line), key = keyOf(line.record), removes = removesRow(line.record)
    const same = (i: number): boolean => i >= g.first && i <= g.last && (g.batch(i)?.head.time ?? line.time) === line.time
    let [lo, hi] = [line.index, line.index]
    while (same(lo - 1)) lo--
    while (same(hi + 1)) hi++
    const all: string[] = []
    for (let i = lo; i <= hi; i++) for (const [k, r] of (g.batch(i)?.records ?? []).entries()) {
      if (byMethod(r) && removesRow(r) === removes && keyOf(r).length === key.length && begins(keyOf(r), key)) all.push(`${i}.${k}`)
    }
    return all
  }

  #group(at: Place): Group {
    const g = this.#groups.find((x) => x.table === at.table && x.group === at.group)
    if (g === undefined) throw new NotHere(`${at.table}/${at.group} is in none of these folders`)
    return g
  }

  /**
   * The lines asked for, oldest first; none for fero's own records (SHAPES 8). Lines of two groups have no order of their own: they are
   * told by their leaders' clocks, and a group's own lines always in its log's order.
   */
  lines(ask: Ask = {}): Line[] {
    const { since } = ask, by = ask.last === undefined && since === undefined ? 1 : -1
    const text = textOf(ask.row ?? [])
    const walks = this.#groups.filter((g) => ask.table === undefined || g.table === ask.table).map((g) => new Walk(g, by, text))
    const out: Line[] = []
    for (;;) {
      let next: Walk | null = null
      for (const w of walks) {
        if (w.batch === null) continue
        // At the same moment the group of the lower number goes first, whichever end it is walked from.
        const ahead = next === null ? -1 : (w.batch.head.time - (next.batch as Batch).head.time) * by
        if (ahead < 0 || (ahead === 0 && by === -1)) next = w
      }
      if (next === null || since !== undefined && (next.batch as Batch).head.time < since) break
      for (const l of next.lines()) if (ask.row === undefined ? l.record.body.kind !== 'skipped' : keyOf(l.record).length > 0 && begins(keyOf(l.record), ask.row)) out.push(l)
      if (ask.last !== undefined && out.length >= ask.last) break
      next.step()
    }
    if (by === 1) return out
    return out.slice(0, ask.last).reverse()
  }

  #record(at: Place): { g: Group, batch: Batch, rec: LogRecord } {
    const g = this.#group(at), batch = g.batch(at.index), rec = batch?.records[at.k]
    if (batch === null || rec === undefined) throw new NotHere(`${at.table}/${at.group}:${at.index}.${at.k} is no line`)
    return { g, batch, rec }
  }

  /** The key a line is about. */
  keyAt(at: Place): readonly Step[] { return keyOf(this.#record(at).rec) }

  /** The rows of `table` under `key` as the lines taken by `time` left them, each with its key. */
  rowsAt(table: string, key: readonly Step[], time: number): (readonly [readonly Step[], unknown])[] {
    if (this.#groups.some((g) => g.table === table && g.first > 1)) throw new NotHere(`the log of ${table} begins after its first lines here`)
    const last = new Map<string, Line>()
    for (const l of this.lines({ table, row: key })) if (l.time <= time && l.record.body.kind === 'change') last.set(JSON.stringify(keyOf(l.record)), l)
    return [...last.values()].flatMap((l) => {
      const { row } = this.row(l)
      return row === undefined ? [] : [[keyOf(l.record), row] as const]
    })
  }

  /** Each state of the rows of `keys` from before their first lines on, by the key's JSON; of none where the log does not go back to those. */
  histories(table: string, keys: readonly (readonly Step[])[]): Map<string, Was[]> {
    if (this.#groups.some((g) => g.table === table && g.first > 1)) return new Map()
    const by = new Map(keys.map((key) => [JSON.stringify(key), { key, lines: [] as Line[] }])), [only, ...more] = by.values()
    for (const l of this.lines({ table, ...(only === undefined || more.length > 0 ? {} : { row: only.key }) })) if (l.record.body.kind === 'change') by.get(JSON.stringify(keyOf(l.record)))?.lines.push(l)
    return new Map([...by].map(([text, { key, lines }]) => {
      const rows = foldOf(key, lines.map((l) => l.record))
      return [text, [{ line: null, seq: 0, row: undefined }, ...lines.map((line, i) => ({ line, seq: line.record.seq, row: rows[i] }))]]
    }))
  }

  /** The row a line is about, right after the line and right before it, by the client's own fold. */
  row(at: Place): RowAt {
    const { g, batch, rec } = this.#record(at), key = keyOf(rec)
    if (key.length === 0) return { row: undefined, prev: undefined }
    const text = textOf(key)
    // Back to the last line before it that says the whole row, then forward from there.
    const back: LogRecord[] = []
    for (let i = at.index, k = at.k; ; i--, k = Infinity) {
      if (i < g.first) {
        if (g.first > 1) throw new NotHere(`${at.table}/${at.group}:${at.index}.${at.k} stands on lines before entry ${g.first}, which are in none of these folders`)
        break
      }
      const mine = ((i === at.index ? batch : g.batch(i, text))?.records ?? []).filter((r, j) => j <= k && r.body.kind === 'change' && keyOf(r).length === key.length && begins(keyOf(r), key))
      const whole = mine.findLastIndex((r) => r !== rec && r.body.kind === 'change' && r.body.change.path.length === 0)
      back.unshift(...mine.slice(Math.max(0, whole)))
      if (whole >= 0) break
    }
    const rows = foldOf(key, back), row = rows.at(-1)
    return { row, prev: back.at(-1) === rec ? rows.at(-2) : row }
  }
}
