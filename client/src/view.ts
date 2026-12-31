// The rows of a whole resource as a link's function gets them (spec/READS.md pick 13): an object
// whose keys are the rows' keys, each giving its row, frozen, as it is now. A client makes one
// over its store (reads.ts); a server over `data`'s lens of a resource, or of a view of one
// (server/backing.ts). It is a proxy that keeps no row, so making one costs the same for ten rows
// as for a million, and a function that never looks at its rows pays for none.
import { type Store, freeze } from './data.ts'

const TRAPS = ['get', 'has', 'ownKeys', 'getOwnPropertyDescriptor', 'set', 'deleteProperty', 'defineProperty', 'setPrototypeOf', 'preventExtensions'] as const

/**
 * A view of rows, live. At its link's end on a client each trap is shadowed by one that throws
 * `ended` (`link-ends.7`), so a live read pays no test for it.
 */
export class View implements ProxyHandler<object> {
  readonly proxy: object
  readonly #rows: Pick<Store, 'row' | 'keys'>

  constructor(rows: Pick<Store, 'row' | 'keys'>) {
    this.#rows = rows
    const target = Object.create(null) as object
    this.proxy = new Proxy(target, this)
    // Node prints a proxy's target, which holds nothing: `console.log(rows)` said `{}`. It asks
    // the target for this one first.
    Object.defineProperty(target, Symbol.for('nodejs.util.inspect.custom'), { value: () => ({ ...this.proxy }), configurable: true })
  }

  get(_t: object, k: string | symbol): unknown { return typeof k === 'string' ? freeze(this.#rows.row(k)) : undefined }
  has(_t: object, k: string | symbol): boolean { return typeof k === 'string' && this.#rows.row(k) !== undefined }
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

  /** Its link ended: every trap throws `e()`. */
  end(e: () => Error): void {
    const no = (): never => { throw e() }
    for (const t of TRAPS) Object.defineProperty(this, t, { value: no })
  }
}
