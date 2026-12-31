// A resource's method table (server/DESIGN.md 2.9; spec/METHODS.md picks 1 and 2): what `methods`
// in the open's options may hold, where each method may be called, and the words it may not be named.
//
// A method is a function, called on the root, or `{ at, run }`, called where `at` says. The table
// is checked whole before the open starts anything, and copied, so app code cannot change it after.
import { rule } from '../../client/src/rule.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { isFn, isPlainObject, isTaken, optionsOf } from '../../client/src/lens.ts'
import type { Handler } from './ctx.ts'

/** Where a method may be called (`call-path.1`): the root alone, as a bare function is; a row; a partition; or any of them. */
type Where = 'root' | 'row' | 'partition' | 'any'

/** One method of a table: where it may be called, and its handler. */
export interface Method { readonly at: Where, readonly run: Handler }
export type Methods = Readonly<Record<string, Method>>

/** What `at` may say, with the way to say the root. */
const PLACES: readonly unknown[] = ['row', 'partition', 'any']
const FORM = 'Give a method as a function, called on the root, or as { at: \'row\', run(arg, ctx) { ... } }, where at is \'row\', \'partition\' or \'any\'.'
/** Forms of API 3.8 that are not built yet. */
const LATER: readonly string[] = ['view', 'pages', 'fold']

/** The method `k` as app code gave it, checked; or a FeroError `config`. */
const methodOf = (name: string, k: string, given: unknown): Method | FeroError => {
  const no = (what: string, hint = FORM): FeroError => refused('config', name, { detail: `the method ${k}, ${what}`, hint })
  if (isFn(given)) return { at: 'root', run: given as Handler }
  if (!isPlainObject(given)) return no('which is not a function')
  const o = optionsOf(given, ['at', 'run'])
  if (typeof o === 'string') return no(`with the key ${o}`, LATER.includes(o) ? `Leave ${o} out: it is not built yet.` : FORM)
  if (!PLACES.includes(o['at'])) return no(`whose at is ${typeof o['at'] === 'string' ? `'${o['at']}'` : 'not text'}`)
  if (!isFn(o['run'])) return no('whose run is not a function')
  return { at: o['at'] as Where, run: o['run'] as Handler }
}

/** A server's method table, checked: a copy of its methods, none when not given, or a FeroError. */
export const methodsOf = (name: string, given: unknown): Methods | null | FeroError => {
  if (given === undefined) return null
  if (given === null || typeof given !== 'object' || Array.isArray(given)) {
    return refused('config', name, { detail: 'methods that is not an object', hint: 'Give methods as an object: { name(arg, ctx) { ... } }.' })
  }
  const table: Record<string, Method> = Object.create(null)
  for (const k of Object.keys(given)) {
    const m = methodOf(name, k, (given as Record<string, unknown>)[k])
    if (m instanceof FeroError) return m
    // Off, it is taken, and a call by its name on a lens is fero's own word.
    if (rule('methods.5', () => k === '' || isTaken(k, m.at === 'row'), false)) {
      return refused('bad-name', name, { detail: k === '' ? 'a method with an empty name' : `the method ${k}, which is a word of fero's where it would be called`, hint: 'Give the method another name.' })
    }
    table[k] = Object.freeze(m)
  }
  return Object.freeze(table)
}

/**
 * Whether `m` may be called on a path of `rows` row steps and `fields` steps below them, in a
 * resource whose row is `depth` steps (`call-path.1`). At depth 1 a partition is the row. A
 * field is a place of its own, which only `'any'` takes.
 */
export const fits = (m: Method, rows: number, fields: number, depth: number): boolean => {
  if (rows > depth || (fields > 0 && rows < depth)) return false
  const place = rows === 0 ? 'root' : fields > 0 ? 'field' : rows === depth ? 'row' : 'partition'
  return m.at === 'any' || m.at === place || (m.at === 'partition' && depth === 1 && place === 'row')
}

/** The most of its methods' names a refusal gives. */
const NAMES_MOST = 1_000

/** The names of `methods`, as a refusal names them (spec/METHODS.md pick 14): empty with none. Half a character becomes U+FFFD. */
export const namesOf = (methods: Methods | null): string => {
  const names = Object.keys(methods ?? {}).join(', ')
  return (names.length <= NAMES_MOST ? names : `${names.slice(0, NAMES_MOST)}...`).replace(/\p{Surrogate}/gu, '\ufffd')
}
