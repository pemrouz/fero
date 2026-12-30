// What a client's open (index.ts) and a server's (server/open.ts) check the same way: the name,
// the options that ask for a server (`open.1`), and the reading keys' values, which the config
// reader (server/config.ts) and a browser's open, its call alone, read alike.
import { type FeroError, refused } from './error.ts'
import { pastCap } from './size.ts'
import { durationOf } from './write.ts'

/**
 * A resource's reading keys (spec/READS.md pick 15, 7.3 item 46's lean), in milliseconds: how
 * long a selection with no link stays subscribed (`linger.ms`), and how long an open looks
 * before it says who is missing (`connect.wait`). The first open of a name sets them.
 */
export interface Keys { readonly linger: number, readonly wait: number }
export const KEYS: Keys = Object.freeze({ linger: 1000, wait: 10_000 })

/** `linger.ms`: whole milliseconds from 0, the `END` at once, to 60,000; else why not. */
export const lingerOf = (v: unknown): number | string =>
  Number.isSafeInteger(v) && (v as number) >= 0 && (v as number) <= 60_000 ? v as number : 'it must be a whole number of milliseconds from 0 to 60000'

/** `connect.wait`: a Duration from 100 ms to 10 minutes, as milliseconds; else why not. */
export const waitOf = (v: unknown): number | string => {
  const ms = durationOf('', v)
  return typeof ms === 'number' && ms >= 100 && ms <= 600_000 ? ms : 'it must be a Duration from 100 ms to 10 minutes, as 10000 or \'10s\''
}

/** The options that make an open a server's; on a client's open each is refused `config`. */
export const SERVER_KEYS: readonly string[] = ['listen', 'dir', 'data', 'copies', 'standbys', 'methods', 'validation', 'schema', 'rules', 'load', 'rows', 'shape']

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
