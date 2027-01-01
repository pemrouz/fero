// The lens (client DESIGN 2.3; API 3.4): a Proxy over a frozen path. A step makes a new lens
// and does nothing else: it sends nothing and keeps no state (`lens.1`). A call reads its last
// step as the verb (`lens.2`): `a.b.set(5)` is the verb `set` on `a.b`, and `a.b.set.set(5)`
// writes the field named `set`. The seven probe names read undefined on every lens, so a lens
// is never a promise and awaiting one gives it back (`lens.3`).
//
// The verbs: `set(value, opts)`, `remove(opts)` and, on a row, `touch(opts)` (a row's new end, its
// value kept) write; `get()` reads once, `connect()` keeps a value live (client.ts, reads.ts) and
// `changes()` reads the log (changes.ts), `past()` what was there (past.ts); `at(...keys)` steps by keys app code holds (`lens.4`), and
// `call(name, arg, opts)` calls a method by a name it holds (`methods.4`); `scan` is
// refused `no-such-method` with no trip (2.11), and so is `batch`, which is the handle's
// (`f.batch`, batch.ts), its hint naming it there. Any other called step is a method call (2.6),
// its first argument the method's and its second the call's options, which the host checks
// (call.ts: none is built yet). An assignment is `set` with no answer, and `delete` is `remove`: a
// refusal at issue throws there and then. `String(lens)` and a template give the lens's path, its
// resource's name first, dot-joined (API 3.4), and send nothing. A hint a user reads names no build
// step or slice: what is not built yet says so.
import { on, rule } from './rule.ts'
import { type FeroError, refused } from './error.ts'

/** The seven probe names (`lens.3`). */
const PROBES = new Set(['then', 'toJSON', 'constructor', '$$typeof', 'asymmetricMatch', 'nodeType', 'subscribe'])

/** The verbs a lens knows; any other called step is a method call. */
const VERBS = new Set(['set', 'remove', 'touch', 'get', 'connect', 'changes', 'past', 'at', 'call'])

/**
 * Verbs not built yet, refused where they are called, with no trip (2.11), each hint naming what
 * it waits for (spec/LOG.md pick 12). A Map, so a name `Object.prototype` holds, such as
 * `toString`, is not found in it.
 */
const LATER: ReadonlyMap<string, string> = new Map([
  ['scan', 'scan() reads every row once, in pages, which is not built yet: read the rows with get() or connect() meanwhile.'],
])

/**
 * The operators (API 3.9's list, the `OpName` of its types): fero's own names on the root lens,
 * where no method may take them (API's `Taken`). On a row, at depth 1, they are free names, so
 * there a call of one is a method call. On the root, left of `connect()` (spec/READS.md pick 18),
 * a function as an argument, and the four of `RIGHT`, are `unencodable` (`line.1`); then, where
 * the host does not hold every row, `not-held` (`line.2`); else `no-such-method`, not built yet.
 * Each with no trip (2.11).
 */
const OPS: ReadonlySet<string> = new Set([
  'eq', 'in', 'gt', 'gte', 'lt', 'lte', 'between', 'az', 'za', 'by', 'group', 'distinct', 'length',
  'sum', 'avg', 'min', 'max', 'median', 'filter', 'map', 'limit', 'reverse', 'byFn', 'lookup',
])

/** The operators that run right of `connect()` alone, each with what stands left of it instead. */
const RIGHT: ReadonlyMap<string, string> = new Map([
  ['limit', '; left of it, za(field, n) keeps n'], ['reverse', '; left of it, za(field) for az(field)'],
  ['byFn', '; left of it, sort by a field: az(field)'], ['lookup', ''],
])

/**
 * Whether `name` is fero's own on a lens, so that no method called there may take it (`methods.5`):
 * a probe name, a verb, `batch`, a verb not built yet; and, but on a row, an operator. It is what
 * the lens below hands to no method.
 */
export const isTaken = (name: string, onRow: boolean): boolean =>
  PROBES.has(name) || VERBS.has(name) || name === 'batch' || LATER.has(name) || (!onRow && OPS.has(name))

/** The refusal of the operator `op` on the root, given `args` (pick 18). */
const leftOf = (host: LensHost, op: string, args: readonly unknown[]): FeroError => {
  const right = RIGHT.get(op)
  // Off, plain data is not asked for: a function goes on to line.2.
  if (right !== undefined && rule('line.1', on, false)) return refused('unencodable', host.name, { detail: `${op}() left of connect()`, hint: `Run ${op}() right of connect(), over a link's value${right}.` })
  if (args.some((a) => holds(a, isFn)) && rule('line.1', on, false)) return refused('unencodable', host.name, { detail: `${op}() given a function`, hint: `Left of connect() stands plain data alone, since code cannot travel: give ${op}() values, or run your function over a link's value, right of connect().` })
  if (!host.every && rule('line.2', on, false)) return refused('not-held', host.name, { detail: `${op}() over every row`, hint: `This process holds no rows to run ${op}() over: name a served view in the resource's methods, or hold them with f.data.connect() and run ${op}() over its value, right of connect().` })
  return refused('no-such-method', host.name, { detail: `the operator ${op}()`, hint: 'Read the rows with get() or connect(): operators are not built yet.' })
}

/** The one key a lens answers that is not a step: it says the value is a lens, and keeps nothing. */
const IS_LENS = Symbol('fero.lens')

/** Whether `v` is a lens: a write of one is `unencodable`, not `set(fn)`. */
export const isLens = (v: unknown): boolean =>
  typeof v === 'function' && (v as unknown as { [IS_LENS]?: unknown })[IS_LENS] === true

/** Whether `v` is app code's own function: a lens is callable too, and is none. */
export const isFn = (v: unknown): v is (...args: unknown[]) => unknown => typeof v === 'function' && !isLens(v)

/** Whether `v` passes `test`, or holds a value that does in a plain object or an array, at any depth up to 61. */
export const holds = (v: unknown, test: (x: unknown) => boolean, depth = 0): boolean => {
  if (test(v)) return true
  if (v === null || typeof v !== 'object' || depth > 61) return false
  const proto: unknown = Object.getPrototypeOf(v)
  const all = proto === Array.prototype ? v as unknown[] : proto === Object.prototype || proto === null ? Object.values(v) : null
  return all !== null && all.some((x) => holds(x, test, depth + 1))
}

/** Whether `v` is a plain object, as options are: its prototype `Object.prototype`, or none. */
export const isPlainObject = (v: unknown): v is Record<string | symbol, unknown> => {
  if (v === null || typeof v !== 'object') return false
  const proto: unknown = Object.getPrototypeOf(v)
  return proto === Object.prototype || proto === null
}

/**
 * The options a plain object gives (2.11): each own key one of `names`, an enumerable data
 * property, so a getter, a hidden key and a symbol are not; one `undefined` is left out. Gives
 * them in the object's order, or the text of the first key that is not so.
 */
export const optionsOf = (o: Record<string | symbol, unknown>, names: readonly string[]): Record<string, unknown> | string => {
  const out: Record<string, unknown> = Object.create(null) as Record<string, unknown>
  for (const k of Reflect.ownKeys(o)) {
    const d = Object.getOwnPropertyDescriptor(o, k)
    if (typeof k !== 'string' || !names.includes(k) || d === undefined || !('value' in d) || d.enumerable !== true) return String(k)
    if (d.value !== undefined) out[k] = d.value
  }
  return out
}

/** What a lens asks of its resource. */
export interface LensHost {
  readonly name: string
  /**
   * Whether `line.2`'s `not-held` is not this host's refusal: so on a server, which serves the
   * resource, though it may host some of its groups only, and on a client while an open here holds
   * every row, `hold: 'all'` (spec/READS.md pick 18).
   */
  readonly every: boolean
  /** A write: `set` or `remove` at `steps`. An assignment gets no handle, and throws a refusal at issue. */
  write(steps: readonly unknown[], verb: 'set' | 'remove', value: unknown, opts: unknown, assign: boolean): unknown
  /** `touch(opts)` at `steps` (spec/SURFACE.md 5.13 pick 7): a row's new end, its value kept. */
  touch(steps: readonly unknown[], opts: unknown): unknown
  /** A method call at `steps`: its name, which app code may give (`call`), its argument, and its options, the call's second argument. */
  call(steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown): unknown
  /** `get()` at `steps`: a promise of the value. */
  get(steps: readonly unknown[], args: readonly unknown[]): unknown
  /** `connect()` at `steps`: a live link's handle. A refusal at issue throws. */
  connect(steps: readonly unknown[], args: readonly unknown[]): unknown
  /** `changes(opts)` at `steps`: a log reader (changes.ts). A refusal at issue throws. */
  changes(steps: readonly unknown[], args: readonly unknown[]): unknown
  /** `past(pos, opts)` at `steps`: a promise of what was there (past.ts). */
  past(steps: readonly unknown[], args: readonly unknown[]): unknown
}

/** Where the verb of a called lens sits: its last step. */
const verbAt = (path: readonly string[]): number => {
  const first = path.findIndex((s) => VERBS.has(s))
  // Off, the first step named like a verb is the verb.
  return rule('lens.2', () => path.length - 1, first < 0 ? path.length - 1 : first)
}

/**
 * `at(...keys)` from `path` (`lens.4`; spec/READS.md pick 22): the lens the Proxy builds, a finite
 * number key as its text, so `f.at(1, 'n')` is `f.data[1].n`, and a probe name a key like any
 * other. Any other kind of key, and `__proto__`, is `bad-key` at the call.
 */
export const at = (host: LensHost, path: readonly string[], keys: readonly unknown[]): unknown => {
  const steps = path.slice()
  for (const k of keys) {
    // Off, a key is taken as its text, whatever its kind.
    if (rule('lens.4', () => (typeof k === 'number' ? !Number.isFinite(k) : typeof k !== 'string' || k === '__proto__'), false)) {
      throw refused('bad-key', host.name, k === '__proto__'
        ? { key: steps, detail: 'at() given the key __proto__', hint: 'Use another key: __proto__ names an object\'s prototype, so no row or field has it.' }
        : { key: steps, detail: `at() given ${typeof k === 'number' ? `the number ${k}` : `a key of type ${typeof k}`}`, hint: 'Give at() each key as text or a finite number.' })
    }
    steps.push(String(k))
  }
  return lens(host, steps)
}

/** A lens over `path`. */
export const lens = (host: LensHost, path: readonly string[]): unknown => {
  const frozen = Object.freeze(path.slice())
  // A function, so the lens can be called; it holds nothing.
  const target = function lens(): void {}
  return new Proxy(target, {
    get(_t, key) {
      if (key === IS_LENS) return true
      // `${lens}` and String(lens) give its path, the resource's name first, dot-joined (API 3.4).
      if (key === Symbol.toPrimitive) return () => [host.name, ...frozen].join('.')
      if (typeof key !== 'string') return undefined
      // Off, a probe name reads as a step like any other.
      if (PROBES.has(key) && rule('lens.3', () => true, false)) return undefined
      return lens(host, [...frozen, key])
    },
    set(_t, key, value) {
      if (typeof key !== 'string') return false
      host.write([...frozen, key], 'set', value, undefined, true)
      return true
    },
    deleteProperty(_t, key) {
      if (typeof key !== 'string') return false
      host.write([...frozen, key], 'remove', undefined, undefined, true)
      return true
    },
    defineProperty() { return false },
    setPrototypeOf() { return false },
    apply(_t, _this, args: unknown[]) {
      if (frozen.length === 0) throw refused('bad-path', host.name, { detail: 'the lens of no step was called' })
      const v = verbAt(frozen)
      const verb = frozen[v] as string
      const steps = frozen.slice(0, v)
      switch (verb) {
        case 'set': return host.write(steps, 'set', args[0], args[1], false)
        case 'remove': return host.write(steps, 'remove', undefined, args[0], false)
        case 'touch': return host.touch(steps, args[0])
        case 'get': return host.get(steps, args)
        case 'connect': return host.connect(steps, args)
        case 'changes': return host.changes(steps, args)
        case 'past': return host.past(steps, args)
        case 'at': return at(host, steps, args)
        // `lens.call(name, arg, opts)` is `lens.name(arg, opts)` (`methods.4`). Off, it calls a method named `call`.
        case 'call': return rule('methods.4', on, false) ? host.call(steps, args[0], args[1], args[2]) : host.call(steps, verb, args[0], args[1])
        default: {
          if (verb === 'batch') throw refused('no-such-method', host.name, { key: steps, detail: 'batch() on a lens', hint: 'Call batch() on the resource\'s handle: f.batch([{ key: [k], value }]).' })
          const later = LATER.get(verb)
          if (later !== undefined) throw refused('no-such-method', host.name, { key: steps, detail: `${verb}()`, hint: later })
          if (steps.length === 0 && OPS.has(verb)) throw leftOf(host, verb, args)
          return host.call(steps, verb, args[0], args[1])
        }
      }
    },
  })
}
