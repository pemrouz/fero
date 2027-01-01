// What rows a resource holds (`resource-shape.1`; spec/GROUPED.md): the word its open gives as
// `rows`, and the byte its check's answer and a server's kind 10 item carry for it.
import { type FeroError, refused } from './error.ts'
import type { Shape } from './codec/answer.ts'

/** `true`: rows, each a partition of its own. `false`: a stream, and no rows. `'grouped'`: a partition is a room of rows. */
export type Rows = boolean | 'grouped'

/** How many steps of a key are its row: its partition's and its own in groups, else one. */
export const depthOf = (rows: Rows): number => (rows === 'grouped' ? 2 : 1)

/** Each word, at its byte. */
const WORDS: readonly Rows[] = [true, false, 'grouped']

/** The word whose byte is `s`. */
export const rowsAt = (s: Shape): Rows => WORDS[s] as Rows

/** Whether `rows` is a word an open may give, or left out. */
export const isRows = (rows: unknown): boolean => rows === undefined || WORDS.includes(rows as Rows)

/** A word as an open says it. */
export const sayRows = (rows: Rows): string => `rows: ${rows === 'grouped' ? "'grouped'" : String(rows)}`

/** `name`, opened as `said`, where its log, or another `by`, says `holds`: `config`, naming both. */
export const otherRows = (name: string, said: Rows, holds: Rows, by = 'its log'): FeroError =>
  refused('config', name, { detail: `${sayRows(said)}, where ${by} holds ${sayRows(holds)}`, hint: `Open it with { ${sayRows(holds)} }, as its first open did, or use another name.` })
