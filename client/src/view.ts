// The rows of a whole resource as a link's function gets them (spec/READS.md pick 13): an object
// whose keys are the rows' keys, each giving its row, frozen, as it is now. A client makes one
// over its store (reads.ts); a server over `data`'s lens of a resource, or of a view of one
// (server/backing.ts). It is a proxy that keeps no row, so making one costs the same for ten rows
// as for a million, and a function that never looks at its rows pays for none. A room's link has
// one of its rows, and the whole of a resource in groups gives each room as one (spec/GROUPED.md).
import { type Store, freeze } from './data.ts'

/** What a view shows: rows by key, each frozen; or rooms by key, each its own rows. */
export type Shown = Rows | Rooms
interface Rows {
  has(key: string): boolean
  keys(): string[]
  row(key: string): unknown
  readonly room?: undefined
}
type Rooms = Omit<Rows, 'row' | 'room'> & { room(key: string): Rows }

/** The rows of a client's store, or of one room of it. */
export const shown = (store: Store, part?: string): Shown => {
  const room = (p: string): Rows => ({
    has: (key) => store.row(p, key) !== undefined,
    keys: () => {
      const out: string[] = []
      store.each((_p, key) => { out.push(key) }, p)
      return out
    },
    row: (key) => freeze(store.row(p, key)),
  })
  if (part !== undefined) return room(part)
  return { has: store.has, keys: store.parts, ...(store.grouped ? { room } : { row: (p: string) => freeze(store.row(p)) }) }
}

const TRAPS = ['get', 'has', 'ownKeys', 'getOwnPropertyDescriptor', 'set', 'deleteProperty', 'defineProperty', 'setPrototypeOf', 'preventExtensions'] as const

/**
 * A view of rows, live. At its link's end on a client each trap is shadowed by one that throws
 * `ended` (`link-ends.7`), so a live read pays no test for it.
 */
export class View implements ProxyHandler<object> {
  readonly proxy: object
  readonly #rows: Shown

  constructor(rows: Shown) {
    this.#rows = rows
    const target = Object.create(null) as object
    this.proxy = new Proxy(target, this)
    // Node prints a proxy's target, which holds nothing: `console.log(rows)` said `{}`. It asks
    // the target for this one first.
    Object.defineProperty(target, Symbol.for('nodejs.util.inspect.custom'), { value: () => ({ ...this.proxy }), configurable: true })
  }

  get(_t: object, k: string | symbol): unknown {
    if (typeof k !== 'string') return undefined
    const rows = this.#rows
    if (rows.room === undefined) return rows.row(k)
    return rows.has(k) ? this.#under(rows.room(k)) : undefined
  }
  has(_t: object, k: string | symbol): boolean { return typeof k === 'string' && this.#rows.has(k) }
  ownKeys(): string[] { return this.#rows.keys() }
  // A getter and no value: a loop over the entries asks for each key's descriptor and then its
  // value, so a value given here too is frozen for nothing.
  getOwnPropertyDescriptor(_t: object, k: string | symbol): PropertyDescriptor | undefined {
    return this.has(_t, k) ? { get: () => this.get(_t, k), enumerable: true, configurable: true } : undefined
  }
  set(): boolean { return false }
  deleteProperty(): boolean { return false }
  defineProperty(): boolean { return false }
  setPrototypeOf(): boolean { return false }
  // The target holds no key, so once it took no more keys, the engine would refuse to list the rows.
  preventExtensions(): boolean { return false }

  /** A room's view: each read of it asks this one first, so it throws once this one's link ended. */
  #under(rows: Rows): object {
    const asks = <A extends unknown[], R>(f: (...a: A) => R) => (...a: A): R => { this.live(); return f(...a) }
    return new View({ has: asks(rows.has), keys: asks(rows.keys), row: asks(rows.row) }).proxy
  }

  /** Nothing, while its link lives. */
  live(): void {}

  /** Its link ended: every trap throws `e()`, and `live`. */
  end(e: () => Error): void {
    const no = (): never => { throw e() }
    for (const t of [...TRAPS, 'live']) Object.defineProperty(this, t, { value: no })
  }
}
