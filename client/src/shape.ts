// What rows a resource holds (`resource-shape.1`; spec/GROUPED.md): the word its open gives as
// `rows`, and the byte its check's answer and a server's kind 10 item carry for it.
import { type FeroError, refused } from './error.ts'
import type { Shape } from './codec/answer.ts'

/** `true`: rows, each a partition of its own. `false`: a stream, and no rows. `'grouped'`: a partition is a room of rows. */
export type Rows = boolean | 'grouped'

/** Each word, at its byte. */
const WORDS: readonly Rows[] = [true, false, 'grouped']

/** The word whose byte is `s`. */
export const rowsAt = (s: Shape): Rows => WORDS[s] as Rows

/** Whether `rows` is a word an open may give, or left out. */
export const isRows = (rows: unknown): boolean => rows === undefined || WORDS.includes(rows as Rows)

/** A word as an open says it. */
export const sayRows = (rows: Rows): string => `rows: ${rows === 'grouped' ? "'grouped'" : String(rows)}`

/** `name`, opened as `said`, whose log says `holds`: `config`, naming both. */
export const otherRows = (name: string, said: Rows, holds: Rows): FeroError =>
  refused('config', name, { detail: `${sayRows(said)}, where its log holds ${sayRows(holds)}`, hint: `Open it with { ${sayRows(holds)} }, as its first open did, or use another name.` })
