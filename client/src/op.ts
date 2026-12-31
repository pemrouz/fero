// Ops (API.md 3.7 and 6; spec/SURFACE.md 5.6 picks 3 to 6 and 12 to 16): a value the leader works
// out on what a write's path holds at the log end, so a read-then-write needs no read here. The
// answer carries the result, `ack.value`.
//
// - `op.incr(n, { min, max })` adds `n`, and with bounds is refused `conflict` when the sum would
//   pass one; `op.max(x)` and `op.min(x)` keep the larger or the smaller. Each takes numbers, and
//   the leader works them as JavaScript's numbers do.
// - `op.now(plus)` is the leader's time, and `plus` more, a Duration.
// - `op.push(...items)` puts items at an array's end; the result is its new length.
// - `op.merge(fields)` sets each key of `fields` as a field of the row, all or none, or the whole
//   row when there is none (5.9; `field-records.1`): on a row's lens only. It has no result.
//
// An op is a set's whole value, on a row's lens or a field's, in a verb, the array form, an
// assignment or a batch's item. It does nothing until a write takes it, so `op.*` never throws:
// what it was given is checked where the write is issued (change.ts).

/** An op's name, as API.md 6 declares them. */
export type OpName = 'incr' | 'push' | 'merge' | 'max' | 'min' | 'now'

/** An op as app code holds it: frozen, read only by the write it is given to. To TypeScript, `On` is what it may stand on, and `R` its result. */
export class Op<On = any, R = any> {
  readonly __op: OpName
  declare readonly __on: On
  declare readonly __result: R
  readonly #args: readonly unknown[]

  constructor(name: OpName, args: readonly unknown[]) {
    this.__op = name
    this.#args = Object.freeze([...args])
    Object.freeze(this)
  }

  /** What it was given, for the write that takes it. */
  static args(o: Op): readonly unknown[] { return o.#args }

  get [Symbol.toStringTag](): string { return 'fero.op' }
}

/** Whether `v` is an op. */
export const isOp = (v: unknown): v is Op => v instanceof Op

/** The ops, as values: `set(op.incr(-1, { min: 0 }))`. */
export const op = Object.freeze({
  incr: (...args: unknown[]): Op => new Op('incr', args),
  push: (...args: unknown[]): Op => new Op('push', args),
  merge: (...args: unknown[]): Op => new Op('merge', args),
  max: (...args: unknown[]): Op => new Op('max', args),
  min: (...args: unknown[]): Op => new Op('min', args),
  now: (...args: unknown[]): Op => new Op('now', args),
}) as {
  incr(n: number, bounds?: { min?: number, max?: number }): Op<number, number>
  push<I extends readonly unknown[]>(...items: I): Op<readonly I[number][], number>
  merge<F extends object>(fields: F): Op<F, undefined>
  max(x: number): Op<number, number>
  min(x: number): Op<number, number>
  now(plus?: number | string): Op<number, number>
}
