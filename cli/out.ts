// How a command prints (cli/DESIGN.md 1.3): a result goes to standard output, everything else to
// standard error. The text is for people; `--json` is for programs.
import type { Entry } from '../client/src/fold.ts'

/** A line of a result. */
export const say = (line: string): void => { process.stdout.write(`${line}\n`) }

/** A long result's lines, many to a write: a write a line would cost more than the lines. */
export const sayAll = (lines: readonly string[]): void => {
  for (let i = 0; i < lines.length; i += 10_000) say(lines.slice(i, i + 10_000).join('\n'))
}

/** A line for the person alone: an error, a note, how a run goes. */
export const note = (line: string): void => { process.stderr.write(`${line}\n`) }

/** An error's two lines: what went wrong, then what to do next. */
export const wrong = (what: string, hint: string): void => {
  note(`fero: ${flat(what.replace(/^fero: /, ''))}`)
  if (hint !== '') note(`      ${hint}`)
}

/** Bytes have no form in JSON: they are shown as base64 text, a `Buffer`'s too, which makes one of its own first. */
function plain (this: Readonly<Record<string, unknown>>, k: string, v: unknown): unknown {
  const was = this[k]
  return was instanceof Uint8Array ? Buffer.from(was).toString('base64') : v
}

/** A value as JSON, on one line. */
export const json = (v: unknown): string => JSON.stringify(v, plain) ?? 'null'

export const isObject = (v: unknown): v is Readonly<Record<string, unknown>> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Uint8Array)

/** A value for a person: JSON with room between its parts. */
export const shown = (v: unknown): string => {
  if (Array.isArray(v)) return `[${v.map(shown).join(', ')}]`
  if (!isObject(v)) return json(v)
  const parts = Object.entries(v).map(([k, x]) => `${JSON.stringify(k)}: ${shown(x)}`)
  return parts.length === 0 ? '{}' : `{ ${parts.join(', ')} }`
}

/** A text on one line, with nothing in it that steers a terminal: a row's name and a method's own words may hold anything. */
export const flat = (s: string): string => s.replace(/[\x00-\x1f\x7f-\x9f\u2028\u2029]+/g, ' ')

/** A cell of a table: text as it is, anything else as `shown`. */
const cell = (v: unknown): string => (v === undefined ? '' : typeof v === 'string' ? v : shown(v))

/** How many characters a text is: one past 16 bits is two units of a string. */
export const lengthOf = (s: string): number => (/[\ud800-\udfff]/.test(s) ? [...s].length : s.length)
export const cut = (s: string, most: number): string => (lengthOf(s) > most ? `${[...s].slice(0, most - 1).join('')}…` : s)

/** Lines in columns, each as wide as its longest cell; cut at `width` when it is given and known, which a terminal's 0 is not. */
export const table = (head: readonly string[], rows: readonly (readonly unknown[])[], width = Infinity): string[] => {
  const all = [head, ...rows.map((r) => r.map(cell))]
  const wide = head.map((_, i) => all.reduce((w, r) => Math.max(w, lengthOf(r[i] ?? '')), 0))
  return all.map((r) => {
    const line = r.map((c, i) => c + ' '.repeat((wide[i] ?? 0) - lengthOf(c))).join('  ').trimEnd()
    return width > 0 ? cut(line, width) : line
  })
}

/** A row: the words that name it, and its value. */
export type Row = readonly [keys: readonly string[], value: unknown]

/** Rows as a table: under `head` the words that name each, then a column for each field any row has, or one `value` column. */
export const rowsTable = (rows: readonly Row[], head: readonly string[], width?: number): string[] => {
  const one = (v: unknown): unknown => (typeof v === 'string' ? flat(v) : v)
  const fields = rows.every(([, v]) => isObject(v)) ? [...new Set(rows.flatMap(([, v]) => Object.keys(v as object)))] : null
  return table([...head, ...(fields ?? ['value'])], rows.map(([keys, v]) => [...keys.map(flat), ...(fields === null ? [one(v)] : fields.map((f) => one((v as Record<string, unknown>)[f])))]), width)
}

/** The leaves that differ between two values: `qty 3 -> 4`, `note added "x"`, `note removed`. */
const differs = (a: unknown, b: unknown, at: readonly string[]): string[] => {
  if (json(a) === json(b)) return []
  const name = at.length === 0 ? '' : `${at.join(' ')} `
  if (a === undefined) return [`${name}added ${shown(b)}`]
  if (b === undefined) return [`${name}removed`]
  if (!isObject(a) || !isObject(b)) return [`${name}${shown(a)} -> ${shown(b)}`]
  return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((k) => differs(a[k], b[k], [...at, k]))
}

/** One changed row, as `watch` prints it; null when nothing a person sees changed. */
export const change = (name: string, e: Pick<Entry, 'type' | 'row' | 'prev'>): string | null => {
  const row = e.type === 'remove' ? undefined : e.row
  const parts = differs(e.type === 'add' ? undefined : e.prev, row, [])
  return parts.length === 0 ? null : `${name.padEnd(6)}  ${parts.join(', ')}`
}

/** A length of time in one unit: `4 s`, `12 min`, `3 h`, `2 days`. */
export const span = (ms: number): string => {
  const s = Math.max(0, Math.round(ms / 1000))
  if (s < 60) return `${s} s`
  if (s < 3600) return `${Math.floor(s / 60)} min`
  if (s < 172_800) return `${Math.floor(s / 3600)} h`
  return `${Math.floor(s / 86_400)} days`
}
