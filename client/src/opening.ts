// What a client's open (index.ts) and a server's (server/open.ts) check the same way: the name,
// and the options that ask for a server (`open.1`).
import { type FeroError, refused } from './error.ts'

/** The options that make an open a server's; on a client's open each is refused `config`. */
export const SERVER_KEYS: readonly string[] = ['listen', 'dir', 'data', 'copies', 'standbys', 'methods', 'validation', 'schema', 'rules', 'load', 'rows', 'shape']

/** The first of them an open gives, or undefined: one that is undefined is left out. */
export const serverKey = (o: Readonly<Record<string, unknown>>): string | undefined => SERVER_KEYS.find((k) => o[k] !== undefined)

/** `bad-name` for a name no app may open, else null. */
export const badName = (name: unknown): FeroError | null =>
  typeof name === 'string' && name !== '' && !name.startsWith('#') ? null
    : refused('bad-name', String(name), { detail: 'a name that is empty or starts with #', hint: 'Name the resource: a name that starts with # is fero\'s own.' })
