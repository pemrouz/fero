// The app's own values in a saved call (debug/DESIGN.md 2.5): listed by name, so that who sends the
// file sees what it tells; and hidden, each behind a stand-in of its own kind wherever the call has
// it, so that the handler goes the way it went.
import type { File } from './file.ts'

/** The fields of a saved call's file that are the app's whole; beside them each step of a key or a path is. */
const APP = new Set(['arg', 'value', 'result', 'returned', 'threw', 'reason', 'equals', 'min', 'max', 'lock', 'reaches'])
/** The lists of steps that name a row, shown as `row`. */
const KEYS = new Set(['row', 'read', 'check', 'set', 'insert', 'remove', 'call'])

const leaf = (x: unknown): boolean => typeof x !== 'object' || x === null || x instanceof Uint8Array

/** `x` with each value of the app's through `f`, which is told the names it is under, its own last, and with each name of the app's own objects through it too, which is under none. */
const through = (x: unknown, f: (x: unknown, under: readonly string[]) => unknown, under: readonly string[] = [], app = false): unknown => {
  if (leaf(x)) return app ? f(x, under) : x
  if (Array.isArray(x)) return x.map((v) => through(v, f, under, app || leaf(v) && v !== null))
  return Object.fromEntries(Object.entries(x as object).map(([k, v]) => {
    if (app) return [f(k, []) as string, through(v, f, [...under, k], true)]
    return [k, through(v, f, [KEYS.has(k) ? 'row' : k], APP.has(k) || k === 'at')]
  }))
}

/** Two values are one value where this is. */
const same = (x: unknown): string => (x instanceof Uint8Array ? `bytes ${Buffer.from(x).toString('hex')}` : `${typeof x} ${Object.is(x, -0) ? '-0' : String(x)}`)

/** Each value the file holds, by the name it is under: a field's, `arg`, `value`, `returned` or `path`, or `row` for a step of a row's key. */
export const valuesOf = (s: File): Map<string, unknown[]> => {
  const all = new Map<string, Map<string, unknown>>()
  through(s, (x, under) => {
    const name = under.at(-1)
    if (name === undefined || x === undefined) return x
    const has = all.get(name) ?? new Map<string, unknown>()
    all.set(name, has.set(same(x), x))
    return x
  })
  return new Map([...all].map(([name, has]) => [name, [...has.values()]]))
}

/** A text shorter than this is hidden where it stands alone, and not inside a longer one: too many hold it by chance. */
const SHORT = 4

/** The `n`th stand-in for `x`: of its kind, and a text as long and with its letters, digits and signs where they were, so what the handler checks still holds. */
const standIn = (x: unknown, n: number): unknown => {
  if (typeof x === 'bigint') return x < 0n ? -BigInt(n + 1) : BigInt(n + 1)
  if (typeof x === 'number') return (x < 0 ? -1 : 1) * (Number.isInteger(x) ? n + 1 : n + 0.5)
  if (x instanceof Uint8Array) return x.map((_, i) => Math.floor(n / 256 ** (x.length - 1 - i)) % 256)
  let left = n
  return [...x as string].reverse().map((c) => {
    const of = /\p{Lu}/u.test(c) ? 'XABCDEFGHIJKLMNOPQRSTUVWYZ' : /\p{L}/u.test(c) ? 'xabcdefghijklmnopqrstuvwyz' : /\p{N}/u.test(c) ? '0123456789' : c
    const at = left % of.length
    left = Math.floor(left / of.length)
    return of[at]
  }).reverse().join('')
}

/** `s` with each value under one of `names` hidden: that value is then nowhere in the file. A number the handler counts with may send it another way, so the call is run again to see. */
export const hide = (s: File, names: readonly string[]): File => {
  const there = new Set<string>(), hidden = new Map<string, unknown>(), found = new Set<string>()
  through(s, (x, under) => {
    there.add(same(x))
    const name = names.find((n) => under.includes(n))
    if (name === undefined || x === undefined || x === null) return x
    if (typeof x === 'boolean') throw new Error(`${name} is ${x}: a true or false has no stand-in`)
    found.add(name)
    hidden.set(same(x), x)
    return x
  })
  const none = names.find((n) => !found.has(n))
  if (none !== undefined) throw new Error(`the call holds no ${none}: it holds ${[...valuesOf(s).keys()].join(', ')}`)
  const stands = new Map<string, unknown>()
  for (const [is, x] of hidden) {
    // Two values hidden stay two, and none becomes a third the call has.
    for (let n = 0; !stands.has(is); n++) {
      const by = standIn(x, n)
      if (there.has(same(by))) {
        if (n > 9999) throw new Error(`no stand-in is left for ${String(x)}`)
        continue
      }
      there.add(same(by))
      stands.set(is, by)
    }
  }
  const inside = [...hidden].filter(([, x]) => !(x instanceof Uint8Array) && String(x).length >= SHORT)
    .map(([is, x]) => [String(x), String(stands.get(is))] as const).sort(([a], [b]) => b.length - a.length)
  return through(s, (x) => {
    const by = stands.get(same(x))
    return by !== undefined || typeof x !== 'string' ? by ?? x : inside.reduce((text, [was, is]) => text.replaceAll(was, is), x)
  }) as File
}
