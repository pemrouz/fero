// What TypeScript knows of a resource (spec/TYPES.md; `types.1`): its rows, its methods, and what may
// be called where. Types alone, no code: `fero` is given them where a package's entry names it
// (server/types.ts on Node, web.ts in a page). They say what is built, so a call that is not says so.
//
// A form that would be a mistake is a [`Steer`], whose text is the form to write instead:
// TypeScript shows that text at the line. types/wrong.ts holds one line for each.
import type { Op } from './op.ts'
import type { Stop, When } from './world.ts'

// ---- Words ----

/** What a wrong form meets in the types: its text says what to write instead. */
export interface Steer<Msg extends string> { readonly 'fero: write this instead': Msg }
export type Key = string | number
export type Duration = number | `${number}${'ms' | 's' | 'm' | 'h' | 'd'}`
/** A size: a number and a binary unit, 1KB 1,024 bytes (V5-102). */
export type Size = `${number}${'B' | 'KB' | 'MB' | 'GB' | 'TB'}`
/** A version's text, as fero gives it. */
export type Version = string & { readonly __fero: 'version' }
/** A cursor's text, as fero gives it. */
export type Cursor = string & { readonly __fero: 'cursor' }
type Once = { once(ev: 'close', fn: () => void): unknown }
/** What ends a read when it closes: a Node socket, stream or response, a `ws` socket, a WebSocket. */
export type Closes = (Once & { readonly destroyed: boolean, readonly method?: never }) | (Once & { readonly readyState: number }) | { close(): void, readonly readyState: number, onclose: unknown }
/** A record: a change at its whole key, frozen. */
export interface Rec { readonly type: 'update' | 'insert' | 'remove', readonly key: readonly Key[], readonly value: unknown, readonly at?: Key }
type IsAny<T> = 0 extends 1 & T ? true : false
/** A value that stands whole: no step goes below it. */
type Leaf = string | number | boolean | bigint | symbol | null | undefined | Uint8Array | ((...a: never) => unknown)

/** Where a lens points. A row is a partition of its own. */
export type Kind = 'root' | 'row' | 'field'
/**
 * Whose lens it is. A client writes as it likes; `door`, a client of a resource with methods, writes
 * through them alone; a handler writes, and keeps no link.
 */
export type Side = 'client' | 'door' | 'handler'

// ---- Reads ----

/** Every row, by its key. Any key may have no row. */
export interface Rows<Row> { readonly [key: string]: Row | undefined }

export interface GetOpts {
  /** The newest there is, asked of the row's leader. */
  fresh?: true
  signal?: Stop
  timeout?: Duration
  readonly at?: Steer<'get() reads what is there now: read what was there with changes({ from })'>
}

/** How a link ends, beside `disconnect()`. */
export interface LinkOpts {
  signal?: Stop
  /** It ends when this closes: a socket, a stream, a response. */
  until?: Closes
  readonly from?: Steer<'connect() is the newest state: every change from a place is changes({ from })'>
  readonly at?: Steer<'connect() is the newest state: every change from a place is changes({ from })'>
  readonly once?: Steer<'to read once: await lens.get()'>
}

/** One row a commit changed. */
export interface Change<Row> {
  readonly type: 'add' | 'update' | 'remove'
  readonly key: string
  readonly partition: string
  readonly row: Row | undefined
  readonly prev: Row | undefined
  readonly version: Version | undefined
}

/** What changed since the last call, or a loop's last turn. */
export interface Turn<Row, One extends boolean = false> {
  /** The first one: every row there is, as adds. */
  readonly first: boolean
  readonly diff: readonly Change<Row>[]
  /** When it was written, in milliseconds since 1970. */
  readonly time: number | undefined
  /** On a row or a field: the row's version. The whole resource has a `cursor`. */
  readonly version: One extends true ? Version | undefined : Steer<'a version is one row\'s: keep c.cursor for the whole resource'>
  /** The place right after it, for `changes({ from })`. */
  readonly cursor: Cursor
}

/** A commit, as a link's function gets it: a turn, and its records. */
export interface Commit<Row, One extends boolean = false> extends Turn<Row, One> {
  recs(): readonly Rec[]
  text(): string
}

/** A live link. */
export interface Link<V> {
  /** The newest value: once the first is here, until the link ends. */
  readonly value: V
  readonly ready: Promise<this>
  readonly closed: Promise<void>
  readonly cursor: Cursor
  readonly disconnect: () => void
}

/** A link with no function: a loop too, the newest value each turn. */
export interface Live<V, Row, One extends boolean = false> extends Link<V>, AsyncIterable<readonly [value: V, c: Turn<Row, One>]> {}

/** `get`, `connect` and `changes`, on a lens whose value is `V`. */
interface Reads<V, Row, One extends boolean, S extends Side, E> {
  /** Reads it with its version: undefined with no row there. On the whole resource, its place alone. */
  get(opts: GetOpts & { version: true }): Promise<One extends true ? { readonly value: V, readonly version: Version } | undefined : Cursor>
  /** Reads it once. With `when`, once that gives true. */
  get(opts?: GetOpts & { when?: (value: V) => unknown }): Promise<V>
  /** Keeps it: calls `fn` with what is there, then once a commit that changed it. */
  readonly connect: S extends 'handler' ? Steer<'a link would outlive its call: read with get() in a handler'> : Connect<V, Row, One>
  /** Its log: each record from a place, then as they come. */
  readonly changes: S extends 'handler' ? Steer<'read the changes on the handle its open gave, outside the handler'> : ChangesOf<One, E>
}

interface Connect<V, Row, One extends boolean> {
  (fn: (value: V, c: Commit<Row, One>) => unknown, opts?: LinkOpts): Link<V>
  (opts?: LinkOpts): Live<V, Row, One>
}

// ---- The log ----

/** A place on any lens. */
export type Place = Cursor | When | 'earliest' | 'latest'
/** A position: a place, or on a lens of one partition a version or a count back (`Back`). */
export type Pos = Place | Version | number
/**
 * What `P` may be where a lens is of one partition (`O`) or of more: a version and a count back name
 * one partition. A count back typed `number` is most often a time, and a positive one no count back
 * (`position-args.2`).
 */
type Back<P, O extends boolean> = P extends Version | number ? (O extends false ? Steer<'a version or a count back names one partition: on the root give a cursor or a time, new Date(...)'>
  : P extends number ? (number extends P ? Steer<'a time is a Date; a count back is a literal such as -5'> : `${P}` extends `-${string}` ? P : Steer<'a count back is negative: -5 is 5 commits back'>) : P) : P
type BackOpt<P, K extends string, O extends boolean> = [Extract<P, Version | number>] extends [never] ? unknown : { readonly [k in K]?: Back<P, O> }
/** `from` may be a promise of a cursor, awaited first: in `F`'s bound, since a promise beside `F` would leave `F` to its bound. */
export interface LogOpts<F, T> { from?: F, to?: T, credit?: Size, signal?: Stop, until?: Closes }
export type ChangesOpts<F, T, O extends boolean> = LogOpts<F, T> & BackOpt<F, 'from', O> & BackOpt<T, 'to', O>
/**
 * One entry of the log: its record; `value` the whole row a whole-row record wrote, else undefined
 * (`changes.2`); `reason` on a remove fero made.
 */
export interface Entry<Row = unknown> {
  readonly rec: Rec
  readonly value?: Row
  readonly partition: string
  readonly version: Version
  /** When it was written, in milliseconds since 1970. */
  readonly time: number
  /** The resource's name. */
  readonly source: string
  readonly reason?: 'ttl' | 'max' | 'where' | 'session' | 'erased'
}
/** A reader: `cursor` the place after the last entry given, `closed` settled once it ends. */
export interface Changes<E = Entry> extends AsyncIterable<E> { readonly cursor: Cursor, readonly closed: Promise<void>, readonly disconnect: () => void }
/** `changes()` on a lens of one partition (`O` true) or a wider one. */
export type ChangesOf<O extends boolean, E = Entry> = <const F extends Pos | Promise<Cursor> = 'latest', const T extends Pos = 'latest'>(opts?: ChangesOpts<F, T, O>) => Changes<E>

/** An entry below a row: the field's value after the record. */
export interface FieldEntry<V> extends Omit<Entry, 'value'> { readonly value: V }

// ---- Writes ----

/** What a write must find, or it is refused `conflict`: one of these. */
export type Cond<V = unknown> =
  | { version: Version } | { absent: true } | { present: true } | { expired: true } | { equals: V | undefined }
  | { lock: { name: string, token: Version } }

type OnRow = 'a ttl and a while are the row\'s: give them where the row is set'
export interface SetOpts<V = unknown> {
  if?: Cond<V>
  /** The row goes this long after its last write or touch. */
  ttl?: Duration
  /** The row goes when this client's session ends. */
  while?: 'session'
  timeout?: Duration
}
/** A field's write, or a remove. */
export interface FieldOpts<V = unknown> {
  if?: Cond<V>
  timeout?: Duration
  readonly ttl?: Steer<OnRow>
  readonly while?: Steer<OnRow>
}

/** What a write that landed answers. */
export interface Ack {
  readonly key: readonly string[]
  readonly version: Version
  readonly attempt: string
}

/** A write or a call on its way: await it. */
export interface Sent<A = Ack> extends PromiseLike<A> {
  catch<B = never>(fn: (e: unknown) => B | PromiseLike<B>): Promise<A | B>
  finally(fn?: (() => void) | null): Promise<A>
}

/** What an op may stand on, given what a lens holds. */
type On<T> = IsAny<T> extends true ? any
  : NonNullable<T> extends number ? number
  : NonNullable<T> extends readonly (infer I)[] ? readonly I[]
  : NonNullable<T> extends Leaf ? never : Partial<NonNullable<T>>

interface Sets<T, O> {
  /** Lets the leader work it out: `set(op.incr(1))`. The answer's `value` is what it came to. */
  set<R>(value: Op<On<T>, R>, opts?: O): Sent<Ack & { readonly value: R }>
  /** Reads, calls `fn`, and writes what it gives, again if someone else wrote meanwhile. Undefined writes nothing. */
  set(fn: (now: T | undefined) => T | undefined, opts?: { timeout?: Duration }): Sent<Ack | undefined>
  set(value: Exclude<T, undefined>, opts?: O): Sent
}
interface RowWrites<T> extends Sets<T, SetOpts<T>> {
  remove(opts?: FieldOpts<T>): Sent
  /** Keeps the row as it is, and starts its ttl again. */
  touch(opts?: { ttl?: Duration, if?: Cond<T>, timeout?: Duration }): Sent
}
interface FieldWrites<T> extends Sets<T, FieldOpts<T>> {
  remove(opts?: FieldOpts<T>): Sent
  readonly touch: Steer<'a ttl is the row\'s: touch the row'>
}
type NoRoot = 'a write names a row: set each row, or several at once with batch()'
interface RootWrites { readonly set: Steer<NoRoot>, readonly remove: Steer<NoRoot>, readonly touch: Steer<NoRoot> }
type Through = 'this resource has methods, so a client changes it through them alone: call one'
interface DoorWrites { readonly set: Steer<Through>, readonly remove: Steer<Through>, readonly touch: Steer<Through> }

type Writes<T, K extends Kind, S extends Side> =
  S extends 'door' ? DoorWrites : K extends 'root' ? RootWrites : K extends 'row' ? RowWrites<T> : FieldWrites<T>

/** An item of a batch: a row, whole, or a field of one. */
export type Item<Row> =
  | { key: readonly [Key], value: Row | Op<any, any>, if?: Cond<Row>, ttl?: Duration, while?: 'session' }
  | { key: readonly [Key, Key, ...Key[]], value: unknown, if?: Cond, readonly ttl?: Steer<OnRow>, readonly while?: Steer<OnRow> }
  | { key: readonly [Key, ...Key[]], remove: true, if?: Cond }

/** A field named by a text of its own that the row does not have is a mistake; one held in a variable may be any. */
type Named<Row, F> = F extends keyof Row ? F : string extends F ? F : number extends F ? F : Steer<'the row has no such field'>
/** What `T` holds at the path `P`: unknown past a key held in a variable, unless it may be any of an array's. */
type Into<T, P> = IsAny<T> extends true ? any
  : P extends readonly [infer F, ...infer Rest] ? Step<NonNullable<T>, F, Rest> : Exclude<T, undefined>
type Step<T, F, Rest> = F extends keyof T ? Into<T[F], Rest> : T extends readonly (infer I)[] ? Into<I, Rest>
  : string extends F ? unknown : Steer<'the row has no such field'>
/** What a write at a path sets: a row, or what is there below one. */
type Set<Row, P> = P extends readonly [Key, ...infer Rest] ? Rest extends readonly [] ? Row : Into<Row, Rest> : never

/** The array forms, for a path held in a list. `X` is what else a write may say here. */
export interface ArrayWrites<Row, X = unknown> {
  set<R>(path: readonly [Key, ...Key[]], value: Op<any, R>, opts?: SetOpts & X): Sent<Ack & { readonly value: R }>
  set(path: readonly [Key], fn: (now: Row | undefined) => Row | undefined, opts?: { timeout?: Duration }): Sent<Ack | undefined>
  set<const P extends readonly [Key, ...Key[]]>(path: P, value: Set<Row, P>, opts?: (P extends readonly [Key] ? SetOpts<Row> : FieldOpts) & X): Sent
  remove(path: readonly [Key, ...Key[]], opts?: FieldOpts & X): Sent
}
interface ClientWrites<Row> extends ArrayWrites<Row> {
  touch(path: readonly [Key], opts?: { ttl?: Duration, if?: Cond<Row>, timeout?: Duration }): Sent
  /** Several changes to one row, all or none. */
  batch(items: readonly Item<Row>[], opts?: { timeout?: Duration }): Sent<Ack[]>
}
interface DoorArrayWrites extends DoorWrites { readonly batch: Steer<Through> }

// ---- Methods ----

/** What a handler is given beside its argument. */
export interface Ctx<Row = any, K extends Kind = 'root'> {
  /** The lens the call was made on. */
  readonly at: Lens<K extends 'row' ? Row : any, Row, {}, K, 'handler'>
  /** The whole resource. */
  readonly data: Lens<Rows<Row>, Row, {}, 'root', 'handler'>
  batch(items: readonly Item<Row>[], opts?: { timeout?: Duration }): Sent<Ack[]>
  /** Aborts once the handler has ended. */
  readonly signal: Stop
  now(): number
  id(): string
}

/** A method: a function, called on the whole resource; or one called on a row, or on any path. */
export type Method<Row = any> =
  | ((arg: any, ctx: Ctx<Row, 'root'>) => unknown)
  | { readonly at: 'row' | 'partition', readonly run: (arg: any, ctx: Ctx<Row, 'row'>) => unknown }
  | { readonly at: 'any', readonly run: (arg: any, ctx: Ctx<Row, 'field'>) => unknown }
export type Methods<Row = any> = Readonly<Record<string, Method<Row>>>

export interface CallOpts {
  timeout?: Duration
  /** Try again when no answer came, though it may have run. */
  retry?: true
}

type RunOf<H> = H extends { readonly run: infer F } ? F : H
type ArgsOf<H> = RunOf<H> extends (arg: infer A, ...more: any[]) => unknown
  ? (undefined extends A ? [arg?: A, opts?: CallOpts] : [arg: A, opts?: CallOpts]) : never
type AnswerOf<H> = RunOf<H> extends (...args: any[]) => infer R ? Awaited<R> : never
type PlaceOf<H> = H extends { readonly at: infer W } ? (W extends 'any' ? Kind : 'row') : 'root'
/** The methods of `M` that may be called at `K`. */
type CallsAt<M, K extends Kind> = { readonly [N in keyof M as K extends PlaceOf<M[N]> ? N : never]: (...args: ArgsOf<M[N]>) => Sent<AnswerOf<M[N]>> }
/** `call(name, arg)`: by a name held in a variable. Rows typed alone say nothing of methods, so any name goes. */
type CallAt<M, K extends Kind> = keyof M extends never
  ? (name: string, arg?: unknown, opts?: CallOpts) => Sent<any>
  : <N extends keyof CallsAt<M, K>>(name: N, ...args: N extends keyof M ? ArgsOf<M[N]> : never) => Sent<N extends keyof M ? AnswerOf<M[N]> : never>

type Verb = 'get' | 'connect' | 'changes' | 'set' | 'remove' | 'touch' | 'batch' | 'at' | 'call' | 'past' | 'scan' | Probe
type Operator = 'eq' | 'in' | 'gt' | 'gte' | 'lt' | 'lte' | 'between' | 'az' | 'za' | 'by' | 'group' | 'distinct' | 'length'
  | 'sum' | 'avg' | 'min' | 'max' | 'median' | 'filter' | 'map' | 'limit' | 'reverse' | 'byFn' | 'lookup'
/** Refuses a method named as one of fero's words, where it is declared (`methods.5`). */
export type NoClash<M> = { readonly [N in keyof M]: N extends Verb | (M[N] extends { readonly at: 'row' } ? never : Operator)
  ? Steer<'this is a word of fero\'s where it would be called: give the method another name'> : M[N] }

// ---- The lens ----

type Probe = 'then' | 'toJSON' | 'constructor' | '$$typeof' | 'asymmetricMatch' | 'nodeType' | 'subscribe'
interface NotSteps {
  readonly then: undefined
  readonly toJSON: undefined
  readonly subscribe: Steer<'a lens is not a store: connect(fn)'>
  readonly batch: Steer<'batch() is the handle\'s: f.batch([{ key, value }])'>
  readonly past: Steer<'not built yet: read its records with changes({ from })'>
  readonly scan: Steer<'not built yet: read the rows with get() or connect()'>
}
/** Operators over every row are not built yet: they name what to write till then. */
type NoOperators = { readonly [N in Operator]: Steer<'not built yet: work it out from the rows, in connect(rows => ...)'> }

type Value<T, Row, K extends Kind> = K extends 'root' ? Rows<Row> : T | undefined
type EntryAt<T, Row, K extends Kind> = K extends 'field' ? FieldEntry<T | undefined> : Entry<Row>

type Steps<T, Row, M, K extends Kind, S extends Side> =
  K extends 'root' ? (IsAny<Row> extends true ? { [key: string]: any } : { readonly [key: string]: Lens<Row, Row, M, 'row', S> })
  : IsAny<T> extends true ? { [key: string]: any }
  : NonNullable<T> extends Leaf ? unknown
  : NonNullable<T> extends readonly (infer I)[] ? { readonly [i: number]: Lens<I, Row, M, 'field', S> }
  : { readonly [P in keyof NonNullable<T>]-?: Lens<NonNullable<T>[P], Row, M, 'field', S> }

/** `at(...keys)`: the lens of keys held in variables. Past a row's field its value is not checked. */
type At<T, Row, M, K extends Kind, S extends Side> = K extends 'root' ? {
  (row: Key): Lens<Row, Row, M, 'row', S>
  <F extends keyof Row & string>(row: Key, field: F): Lens<Row[F], Row, M, 'field', S>
  <F extends Key>(row: Key, field: Named<Row, F>, ...more: Key[]): Lens<any, Row, M, 'field', S>
} : {
  <F extends keyof T & string>(field: F): Lens<T[F], Row, M, 'field', S>
  <F extends Key>(field: Named<NonNullable<T>, F>, ...more: Key[]): Lens<any, Row, M, 'field', S>
}

/**
 * A lens: the address of the whole resource, a row, or a field. A step makes a longer address and
 * reads nothing; a call does what its last step says. `T` is what is there, `Row` the resource's
 * row, `M` its methods.
 */
export type Lens<T, Row, M, K extends Kind, S extends Side> =
  Reads<Value<T, Row, K>, Row, K extends 'root' ? false : true, S, EntryAt<T, Row, K>>
  & Writes<T, K, S>
  & { readonly at: At<T, Row, M, K, S>, readonly call: CallAt<M, K> }
  & CallsAt<M, K>
  & NotSteps & (K extends 'root' ? NoOperators : unknown)
  & Steps<T, Row, M, K, S>

// ---- The handles ----

/**
 * What a client's open takes: its seeds, or the directories that find them (spec/HEAL.md 2.13);
 * and its reading keys (opening.ts), a Duration's milliseconds or text for `connect.wait`.
 */
export interface OpenOptions {
  server?: false
  hosts?: string | readonly string[]
  rendezvous?: string | readonly string[]
  linger?: { ms?: number }
  connect?: { wait?: Duration }
  /**
   * `'all'`: every row, kept live here until `close()`, for a sync read of every one. A size,
   * `'200MB'`: the rows of links that ended stay up to it, for the next link on them to start from.
   */
  hold?: 'all' | Size
}

declare const typesOf: unique symbol
declare const streamOf: unique symbol
/** What a server's handle says of its resource, for `fero<typeof shop>`. No value has these keys. */
export interface Typed<Row = any, M = any> { readonly name: string, readonly [typesOf]: { readonly row: Row, readonly methods: M } }
export interface TypedStream<Row = any> { readonly name: string, readonly [streamOf]: Row }

/** A resource opened as a client. */
export type Opened<Row = any, M = {}> = {
  readonly name: string
  /** The address of every row. */
  readonly data: Lens<Rows<Row>, Row, M, 'root', keyof M extends never ? 'client' : 'door'>
  readonly at: At<Rows<Row>, Row, M, 'root', keyof M extends never ? 'client' : 'door'>
  /** Ends this handle. */
  close(): Promise<boolean>
} & (keyof M extends never ? ClientWrites<Row> : DoorArrayWrites)

/** A stream's lens: its log, and what puts a record there. */
type NoRows = 'a stream keeps no rows (rows: false): read its log with changes()'
interface StreamReads<Row, One extends boolean> {
  readonly changes: ChangesOf<One, Entry<Row>>
  readonly get: Steer<NoRows>
  readonly connect: Steer<NoRows>
}
/** A stream opened as a client. */
export interface OpenedStream<Row = any> {
  readonly name: string
  readonly data: StreamReads<Row, false> & { readonly [key: string]: StreamReads<Row, true> & { set(value: Row, opts?: { timeout?: Duration }): Sent } }
  set(path: readonly [Key], value: Row, opts?: { timeout?: Duration }): Sent
  close(): Promise<boolean>
}

/** What a client opens, given a type: the type of the server's handle, `typeof shop`, or of a row; or nothing. */
export type ClientOf<S = any> = IsAny<S> extends true ? Opened
  : S extends TypedStream<infer Row> ? OpenedStream<Row> : S extends Typed<infer Row, infer M> ? Opened<Row, M> : Opened<S>
