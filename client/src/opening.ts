// What a client's open (index.ts) and a server's (server/open.ts) check the same way: the name,
// the options that ask for a server (`open.1`), and the reading keys' values, which the config
// reader (server/config.ts) and a browser's open, its call alone, read alike.
import { type FeroError, refused } from './error.ts'
import { pastCap } from './size.ts'
import { durationOf, textMs } from './duration.ts'

/** A size's units, binary (V5-102; owner's 7.3 item 36, answered as a lean). */
const UNITS: Readonly<Record<string, number>> = { B: 1, KB: 2 ** 10, MB: 2 ** 20, GB: 2 ** 30, TB: 2 ** 40 }
const SIZE = /(KB|MB|GB|TB|B)$/

/** A Size in bytes, its number read as the type takes it, by `Number()`; null for anything else. */
export const sizeOf = (v: unknown): number | null => {
  const unit = typeof v === 'string' ? SIZE.exec(v) : null
  return unit === null ? null : textMs((v as string).slice(0, unit.index), UNITS[unit[1] as string] as number)
}
/** `n` bytes as an app reads them: one decimal from a GB up, else whole MB. */
export const sizeText = (n: number): string => (n >= 2 ** 30 ? `${(n / 2 ** 30).toFixed(1)} GB` : `${Math.round(n / 2 ** 20)} MB`)
/** `memory`, the most this process may use, in bytes (spec/MEMORY.md pick 10); else why not. */
export const memoryOf = (v: unknown): number | string => {
  const n = sizeOf(v)
  return n !== null && n >= 2 ** 27 ? n : 'it must be a size from 128MB'
}
/** The least a hold as a size may be (`share.3`; V5-108): 1MB. */
const HOLD_LEAST = 2 ** 20
/** An open's `hold`: `'all'`, every row; a size in bytes, the most closed selections' rows keep, 0 with none given; null for anything else. */
export const holdOf = (v: unknown): 'all' | number | null => {
  if (v === undefined) return 0
  if (v === 'all') return v
  const n = sizeOf(v)
  return n !== null && n >= HOLD_LEAST ? n : null
}

/**
 * A resource's reading keys (spec/READS.md pick 15; V5-108), in milliseconds: how
 * long a selection with no link stays subscribed (`linger.ms`), and how long an open looks
 * before it says who is missing (`connect.wait`). The first open of a name sets them.
 */
export interface Keys { readonly linger: number, readonly wait: number }
export const KEYS: Keys = Object.freeze({ linger: 1000, wait: 10_000 })

/**
 * `linger.ms`: whole milliseconds from 0, the `END` at once, to 60,000, and from a flag or a
 * variable (`text`) their digits; else why not.
 */
const lingerOf = (v: unknown, text: boolean): number | string => {
  const n = text && typeof v === 'string' && /^\d{1,5}$/.test(v) ? Number(v) : v
  return Number.isSafeInteger(n) && (n as number) >= 0 && (n as number) <= 60_000 ? n as number : 'it must be a whole number of milliseconds from 0 to 60000'
}

/**
 * `connect.wait`: a Duration from 100 ms to 10 minutes, as milliseconds, its text from any layer;
 * else why not. The range is the Duration's as given, before it is rounded up to whole
 * milliseconds: 99.5 ms is short of 100, and 100.5 is taken as 101.
 */
const waitOf = (v: unknown): number | string => {
  const [ms, low] = [durationOf('', v), durationOf('', v, 'wait', false)]
  return typeof ms === 'number' && typeof low === 'number' && low >= 100 && ms <= 600_000 ? ms : 'it must be a Duration from 100 ms to 10 minutes, as 10000 or \'10s\''
}

/**
 * The reading keys' one table, which a client's call (index.ts) and the config reader
 * (server/config.ts) read: each key's object and word in a call (`linger: { ms }`), dot-joined its
 * name in every other layer (`linger.ms`); the field of `Keys` it sets; its reader, given whether
 * the value is a flag's or a variable's text; and how to give it, for a refusal's hint.
 */
export const READING = [
  { key: 'linger', word: 'ms', field: 'linger', read: lingerOf, how: 'how long a selection with no link stays subscribed, in whole milliseconds from 0 to 60000' },
  { key: 'connect', word: 'wait', field: 'wait', read: waitOf, how: 'how long an open looks before it says who is missing, a Duration from 100 ms to 10 minutes' },
] as const

/** The options that make an open a server's; on a client's open each is refused `config`. */
export const SERVER_KEYS: readonly string[] = ['listen', 'dir', 'data', 'copies', 'standbys', 'methods', 'check', 'load', 'shape']

/** The first of them an open gives, or undefined: one that is undefined is left out. */
export const serverKey = (o: Readonly<Record<string, unknown>>): string | undefined => SERVER_KEYS.find((k) => o[k] !== undefined)

/** `bad-name` for a name no app may open, else null. */
export const badName = (name: unknown): FeroError | null => {
  if (typeof name !== 'string' || name === '' || name.startsWith('#')) {
    return refused('bad-name', String(name), { detail: 'a name that is empty or starts with #', hint: 'Name the resource: a name that starts with # is fero\'s own.' })
  }
  // A name whose hint could not fit one frame, or that has no UTF-8 form, could never be sent.
  return pastCap(name, 2, 0) ? refused('bad-name', name.slice(0, 64), { detail: 'a name too long for a frame, or with no UTF-8 form', hint: 'Name the resource with a shorter name of whole UTF-8 letters.' }) : null
}
