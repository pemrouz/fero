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

/** Where a lens points. A `room` is the rows under one first key, where a resource keeps its rows in groups. */
export type Kind = 'root' | 'room' | 'row' | 'field'
/** How a resource's rows are kept, its open's `rows`: each a partition of its own; or in groups, a partition being a room of them (spec/GROUPED.md). */
export type Shape = true | 'grouped'
/**
 * Whose lens it is. A client writes as it likes; `door`, a client of a resource with methods, writes
 * through them alone; a handler writes, and keeps no link.
 */
export type Side = 'client' | 'door' | 'handler'

// ---- Reads ----

/** Every row, by its key. Any key may have no row. In groups, `Rows<Rows<Row>>`: each room, by its key. */
export interface Rows<Row> { readonly [key: string]: Row | undefined }

export interface GetOpts {
  /** The newest there is, asked of the row's leader. */
  fresh?: true
  signal?: Stop
  timeout?: Duration
  readonly at?: Steer<'get() reads what is there now: what was there is (await lens.past(pos)).value'>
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

/** One row a commit changed. Its `type` says which of the row now and the one before there are. */
export type Change<Row> = { readonly key: string, readonly partition: string } & (
  | { readonly type: 'add', readonly row: Row, readonly prev: undefined, readonly version: Version }
  | { readonly type: 'update', readonly row: Row, readonly prev: Row, readonly version: Version }
  | { readonly type: 'remove', readonly row: undefined, readonly prev: Row, readonly version: Version | undefined }
)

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

/** What was there: a value, with nothing to end. */
export interface Past<V, Row = any> extends Iterable<readonly [value: V, c: Commit<Row, true>]> {
  readonly value: V
  /** The commit that made it; none before the first. */
  readonly version: Version | undefined
  /** The place right after that, for `changes({ from })` or another `past()`. */
  readonly cursor: Cursor
  /** What was there `n` commits on, or back for a negative `n`: undefined past the window's edge. */
  step(n: number): Past<V, Row> | undefined
}

/** `get`, `connect`, `changes` and `past`, on a lens whose value is `V`, and a room's with no row undefined. */
interface Reads<V, Row, K extends Kind, One extends boolean, S extends Side, E> {
  /** Reads it with its version: undefined with no row there. On the whole resource, its place alone. */
  get(opts: GetOpts & { version: K extends 'room' ? Steer<'a room has no version of its own: read one of its rows with it, room[key].get({ version: true })'> : true }): Promise<One extends true ? { readonly value: V, readonly version: Version } | undefined : Cursor>
  /** Reads it once `when` says it is there. */
  get<W extends Got<V, K>>(opts: GetOpts & { when: (value: Got<V, K>) => value is W }): Promise<W>
  /** Reads it once. With `when`, once that gives true. */
  get(opts?: GetOpts & { when?: (value: Got<V, K>) => unknown }): Promise<Got<V, K>>
  /** Keeps it: calls `fn` with what is there, then once a commit that changed it. */
  readonly connect: S extends 'handler' ? Steer<'a link would outlive its call: read with get() in a handler'> : Connect<V, Row, One>
  /** Its log: each record from a place, then as they come. */
  readonly changes: S extends 'handler' ? Steer<'read the changes on the handle its open gave, outside the handler'> : ChangesOf<One, E>
  /** What was there, right after a version's commit or at a place. With `to`, the commits up to there too: `for (const [value, c] of was)`. */
  readonly past: One extends false ? Steer<'past() is of one row or room: read what every row did from a time, changes({ from: new Date(...) })'>
    : S extends 'handler' ? Steer<'read the past on the handle its open gave, outside the handler'> : PastOf<Got<V, K>, Row>
}

/** What a `get` gives: a room with no row is none, where a link shows it empty. */
type Got<V, K extends Kind> = K extends 'room' ? V | undefined : V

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
export type PastOf<V, Row> = <const P extends Pos | Promise<Cursor>, const T extends Pos = never>(pos: P & Back<P, true>, opts?: { to?: T, signal?: Stop, timeout?: Duration } & BackOpt<T, 'to', true>) => Promise<Past<V, Row>>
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

/** What an op may stand on, given what a lens holds. */
type On<T> = IsAny<T> extends true ? any
  : NonNullable<T> extends number ? number
  : NonNullable<T> extends readonly (infer I)[] ? readonly I[]
  : NonNullable<T> extends Leaf ? never : Partial<NonNullable<T>>

interface Sets<T, O> {
  /** Lets the leader work it out: `set(op.incr(1))`. The answer's `value` is what it came to. */
  set<R>(value: Op<On<T>, R>, opts?: O): Promise<Ack & { readonly value: R }>
  /** Reads, calls `fn`, and writes what it gives, again if someone else wrote meanwhile. Undefined writes nothing. */
  set(fn: (now: T | undefined) => T | undefined, opts?: { timeout?: Duration }): Promise<Ack | undefined>
  set(value: Exclude<T, undefined>, opts?: O): Promise<Ack>
}
interface RowWrites<T> extends Sets<T, SetOpts<T>> {
  remove(opts?: FieldOpts<T>): Promise<Ack>
  /** Keeps the row as it is, and starts its ttl again. */
  touch(opts?: { ttl?: Duration, if?: Cond<T>, timeout?: Duration }): Promise<Ack>
}
interface FieldWrites<T> extends Sets<T, FieldOpts<T>> {
  remove(opts?: FieldOpts<T>): Promise<Ack>
  readonly touch: Steer<'a ttl is the row\'s: touch the row'>
}
/** A room is written whole: its rows replaced by these, or all gone. */
interface RoomWrites<Row> {
  set(rows: { readonly [key: string]: Row }, opts?: Omit<FieldOpts, 'if'>): Promise<Ack>
  remove(opts?: Omit<FieldOpts, 'if'>): Promise<Ack>
  readonly touch: Steer<'a ttl is the row\'s: touch the row'>
}
type NoRoot = 'a write names a row: set each row, or several at once with batch()'
interface RootWrites { readonly set: Steer<NoRoot>, readonly remove: Steer<NoRoot>, readonly touch: Steer<NoRoot> }
type Through = 'this resource has methods, so a client changes it through them alone: call one'
interface DoorWrites { readonly set: Steer<Through>, readonly remove: Steer<Through>, readonly touch: Steer<Through> }

type Writes<T, Row, K extends Kind, S extends Side> =
  S extends 'door' ? DoorWrites : K extends 'root' ? RootWrites : K extends 'room' ? RoomWrites<Row> : K extends 'row' ? RowWrites<T> : FieldWrites<T>

/** A row's key, as a path: in groups its room's and its own. */
type RowKey<G extends Shape> = G extends 'grouped' ? readonly [Key, Key] : readonly [Key]
/** A path to a row, or to a place below one. */
type Path<G extends Shape> = readonly [...RowKey<G>, ...Key[]]

/** An item of a batch: a row, whole, or a field of one. */
export type Item<Row, G extends Shape = true> =
  | { key: RowKey<G>, value: Row | Op<any, any>, if?: Cond<Row>, ttl?: Duration, while?: 'session' }
  | { key: readonly [...RowKey<G>, Key, ...Key[]], value: unknown, if?: Cond, readonly ttl?: Steer<OnRow>, readonly while?: Steer<OnRow> }
  | { key: Path<G>, remove: true, if?: Cond }

/** A field named by a text of its own that the row does not have is a mistake; one held in a variable may be any. */
type Named<Row, F> = F extends keyof Row ? F : string extends F ? F : number extends F ? F : Steer<'the row has no such field'>
/** What `T` holds at the path `P`: unknown past a key held in a variable, unless it may be any of an array's. */
type Into<T, P> = IsAny<T> extends true ? any
  : P extends readonly [infer F, ...infer Rest] ? Step<NonNullable<T>, F, Rest> : Exclude<T, undefined>
type Step<T, F, Rest> = F extends keyof T ? Into<T[F], Rest> : T extends readonly (infer I)[] ? Into<I, Rest>
  : string extends F ? unknown : Steer<'the row has no such field'>
/** What a write at a path sets: a row, or what is there below one. */
type Set<Row, P, G extends Shape> = P extends readonly [...RowKey<G>, ...infer Rest] ? Rest extends readonly [] ? Row : Into<Row, Rest> : never

/** The array forms, for a path held in a list. `X` is what else a write may say here. */
export interface ArrayWrites<Row, X = unknown, G extends Shape = true> {
  set<R>(path: Path<G>, value: Op<any, R>, opts?: SetOpts & X): Promise<Ack & { readonly value: R }>
  set(path: RowKey<G>, fn: (now: Row | undefined) => Row | undefined, opts?: { timeout?: Duration }): Promise<Ack | undefined>
  set<const P extends Path<G>>(path: P, value: Set<Row, P, G>, opts?: (P extends RowKey<G> ? SetOpts<Row> : FieldOpts) & X): Promise<Ack>
  remove(path: Path<G>, opts?: FieldOpts & X): Promise<Ack>
}
interface ClientWrites<Row, G extends Shape> extends ArrayWrites<Row, unknown, G> {
  touch(path: RowKey<G>, opts?: { ttl?: Duration, if?: Cond<Row>, timeout?: Duration }): Promise<Ack>
  /** Several changes to one row, or in groups to one room, all or none. */
  batch(items: readonly Item<Row, G>[], opts?: { timeout?: Duration }): Promise<Ack[]>
}
interface DoorArrayWrites extends DoorWrites { readonly batch: Steer<Through> }

// ---- Methods ----

/** What a handler is given beside its argument. */
export interface Ctx<Row = any, K extends Kind = 'root', G extends Shape = true> {
  /** The lens the call was made on. */
  readonly at: Lens<K extends 'row' ? Row : any, Row, {}, K, 'handler', G>
  /** The whole resource. */
  readonly data: Lens<any, Row, {}, 'root', 'handler', G>
  batch(items: readonly Item<Row, G>[], opts?: { timeout?: Duration }): Promise<Ack[]>
  /** Aborts once the handler has ended. */
  readonly signal: Stop
  now(): number
  id(): string
}

/** Where a partition's method is called: a row, or in groups a room. */
type PartAt<G> = G extends 'grouped' ? 'room' : 'row'
/** A method: a function, called on the whole resource; or one called on a row, on a partition, or on any path. */
export type Method<Row = any, G extends Shape = true> =
  | ((arg: any, ctx: Ctx<Row, 'root', G>) => unknown)
  | { readonly at: 'row', readonly run: (arg: any, ctx: Ctx<Row, 'row', G>) => unknown }
  | { readonly at: 'partition', readonly run: (arg: any, ctx: Ctx<Row, PartAt<G>, G>) => unknown }
  | { readonly at: 'any', readonly run: (arg: any, ctx: Ctx<Row, 'field', G>) => unknown }
export type Methods<Row = any, G extends Shape = true> = Readonly<Record<string, Method<Row, G>>>

export interface CallOpts {
  timeout?: Duration
  /** Try again when no answer came, though it may have run. */
  retry?: true
}

type RunOf<H> = H extends { readonly run: infer F } ? F : H
type ArgsOf<H> = RunOf<H> extends (arg: infer A, ...more: any[]) => unknown
  ? (undefined extends A ? [arg?: A, opts?: CallOpts] : [arg: A, opts?: CallOpts]) : never
type AnswerOf<H> = RunOf<H> extends (...args: any[]) => infer R ? Awaited<R> : never
type PlaceOf<H, G> = H extends { readonly at: infer W } ? (W extends 'any' ? Kind : W extends 'partition' ? PartAt<G> : 'row') : 'root'
/** The methods of `M` that may be called at `K`. */
type CallsAt<M, K extends Kind, G> = { readonly [N in keyof M as K extends PlaceOf<M[N], G> ? N : never]: (...args: ArgsOf<M[N]>) => Promise<AnswerOf<M[N]>> }
/** `call(name, arg)`: by a name held in a variable. Rows typed alone say nothing of methods, so any name goes. */
type CallAt<M, K extends Kind, G> = keyof M extends never
  ? (name: string, arg?: unknown, opts?: CallOpts) => Promise<any>
  : <N extends keyof CallsAt<M, K, G>>(name: N, ...args: N extends keyof M ? ArgsOf<M[N]> : never) => Promise<N extends keyof M ? AnswerOf<M[N]> : never>

type Verb = 'get' | 'connect' | 'changes' | 'set' | 'remove' | 'touch' | 'batch' | 'at' | 'call' | 'past' | 'scan' | Probe
type Operator = 'eq' | 'in' | 'gt' | 'gte' | 'lt' | 'lte' | 'between' | 'az' | 'za' | 'by' | 'group' | 'distinct' | 'length'
  | 'sum' | 'avg' | 'min' | 'max' | 'median' | 'filter' | 'map' | 'limit' | 'reverse' | 'byFn' | 'lookup'
/** Refuses a method named as one of fero's words, where it is declared (`methods.5`): those names alone are in it, for TypeScript 5.9 loses a method's `ctx` where the others are too. */
export type NoClash<M> = { readonly [N in keyof M as N extends Verb | (M[N] extends { readonly at: 'row' } ? never : Operator) ? N : never]:
  Steer<'this is a word of fero\'s where it would be called: give the method another name'> }

// ---- The lens ----

type Probe = 'then' | 'toJSON' | 'constructor' | '$$typeof' | 'asymmetricMatch' | 'nodeType' | 'subscribe'
interface NotSteps {
  readonly then: undefined
  readonly toJSON: undefined
  readonly subscribe: Steer<'a lens is not a store: connect(fn)'>
  readonly batch: Steer<'batch() is the handle\'s: f.batch([{ key, value }])'>
  readonly scan: Steer<'not built yet: read the rows with get() or connect()'>
}
/** Operators over every row are not built yet: they name what to write till then. */
type NoOperators = { readonly [N in Operator]: Steer<'not built yet: work it out from the rows, in connect(rows => ...)'> }

type Value<T, Row, K extends Kind, G> = K extends 'root' ? (G extends 'grouped' ? Rows<Rows<Row>> : Rows<Row>) : K extends 'room' ? Rows<Row> : T | undefined
type EntryAt<T, Row, K extends Kind> = K extends 'field' ? FieldEntry<T | undefined> : Entry<Row>

/** What a first key names: a row, or a room of them. */
type First<Row, M, S extends Side, G extends Shape> = G extends 'grouped' ? Lens<Rows<Row>, Row, M, 'room', S, G> : Lens<Row, Row, M, 'row', S, G>

type Steps<T, Row, M, K extends Kind, S extends Side, G extends Shape> =
  K extends 'root' | 'room' ? (IsAny<Row> extends true ? { [key: string]: any } : { readonly [key: string]: K extends 'root' ? First<Row, M, S, G> : Lens<Row, Row, M, 'row', S, G> })
  : IsAny<T> extends true ? { [key: string]: any }
  : NonNullable<T> extends Leaf ? unknown
  : NonNullable<T> extends readonly (infer I)[] ? { readonly [i: number]: Lens<I, Row, M, 'field', S, G> }
  : { readonly [P in keyof NonNullable<T>]-?: Lens<NonNullable<T>[P], Row, M, 'field', S, G> }

/** The row at the keys `R`, and a place below it. */
interface RowAt<R extends readonly Key[], Row, M, S extends Side, G extends Shape> {
  (...row: R): Lens<Row, Row, M, 'row', S, G>
  <F extends keyof Row & string>(...path: [...row: R, field: F]): Lens<Row[F], Row, M, 'field', S, G>
  <F extends Key>(...path: [...row: R, field: Named<Row, F>, ...more: Key[]]): Lens<any, Row, M, 'field', S, G>
}
/** `at(...keys)`: the lens of keys held in variables. Past a row's field its value is not checked. */
type At<T, Row, M, K extends Kind, S extends Side, G extends Shape> =
  K extends 'root' ? (G extends 'grouped' ? { (room: Key): First<Row, M, S, G> } & RowAt<[room: Key, row: Key], Row, M, S, G> : RowAt<[row: Key], Row, M, S, G>)
  : K extends 'room' ? RowAt<[row: Key], Row, M, S, G>
  : {
    <F extends keyof T & string>(field: F): Lens<T[F], Row, M, 'field', S, G>
    <F extends Key>(field: Named<NonNullable<T>, F>, ...more: Key[]): Lens<any, Row, M, 'field', S, G>
  }

/**
 * A lens: the address of the whole resource, a room, a row, or a field. A step makes a longer
 * address and reads nothing; a call does what its last step says. `T` is what is there, `Row` the
 * resource's row, `M` its methods, `G` how its rows are kept.
 */
export type Lens<T, Row, M, K extends Kind, S extends Side, G extends Shape = true> =
  Reads<Value<T, Row, K, G>, Row, K, K extends 'root' ? false : true, S, EntryAt<T, Row, K>>
  & Writes<T, Row, K, S>
  & { readonly at: At<T, Row, M, K, S, G>, readonly call: CallAt<M, K, G> }
  & CallsAt<M, K, G>
  & NotSteps & (K extends 'root' | 'room' ? NoOperators : unknown)
  & Steps<T, Row, M, K, S, G>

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
  /** How the resource keeps its rows, as its first open said for good: `'grouped'`, in groups (spec/GROUPED.md); false, a stream of none. Left out, the servers say. */
  rows?: Shape | false
}

/** What `fero.drop()` takes: where the table's servers are, as an open does, and how long its caller waits. */
export interface DropOptions {
  hosts?: string | readonly string[]
  rendezvous?: string | readonly string[]
  /** How long until the call is refused: 10 s, where it is not given. The removal itself goes on. */
  timeout?: Duration
}

declare const typesOf: unique symbol
declare const streamOf: unique symbol
/** What a server's handle says of its resource, for `fero<typeof shop>`. No value has these keys. */
export interface Typed<Row = any, M = any, G = any> { readonly name: string, readonly [typesOf]: { readonly row: Row, readonly methods: M, readonly rows: G } }
export interface TypedStream<Row = any> { readonly name: string, readonly [streamOf]: Row }

/** One path this process has links open on (spec/CLUSTER.md pick 4). */
export interface OpenLink {
  readonly path: readonly Key[]
  readonly kind: 'connect' | 'changes' | 'hold'
  readonly count: number
  /** When the oldest of them was opened, in ms since 1970. */
  readonly since: number
}
/** What this process knows of a resource's servers, and has open there. What no server has said yet is undefined. */
export interface ClusterValue {
  readonly id: string | undefined
  /** This process's session, and the servers it has a connection to now. */
  readonly me: { readonly id: string, readonly role: 'client', readonly peers: readonly string[] }
  readonly members: readonly string[] | undefined
  /** Each group by its number, and its leader: null while none is known. */
  readonly groups: Readonly<Record<number, { readonly leader: string | null }>> | undefined
  readonly links: readonly OpenLink[]
  readonly health: readonly HealthRow[]
}
/** Something a process has to say of itself, and what to do about it: none while all is well. */
export interface HealthRow {
  /** `memory`: much of what this process may use is used (spec/MEMORY.md). */
  readonly kind: 'memory'
  readonly severity: 'info' | 'warn' | 'down'
  /** When it began, in ms since 1970. */
  readonly since: number
  readonly message: string
  readonly fix: string
}
/** A write or a method call that is not committed; or, from `lookup`, how one ended. */
export interface WriteRow {
  /** What an error and an answer call `attempt`. */
  readonly attempt: string
  readonly key: readonly string[]
  /** `unknown`: its caller was told that nobody could say, and its answer is still to come, or never will. */
  readonly state: 'pending' | 'committed' | 'refused' | 'unknown'
  /** A call's method. */
  readonly method?: string
  /** What its caller was told. */
  readonly code?: string
  /** A committed write's. */
  readonly version?: string
}
/** State of this process's own, read with no trip: frozen, and the same object until it changes. */
export interface Watched<T> {
  readonly value: T
  /** `fn` is given the value a microtask from now, and then after each change. */
  connect(fn: (now: T) => void, opts?: Pick<LinkOpts, 'signal' | 'until'>): { readonly disconnect: () => void }
}
/** `f.cluster`. */
export interface Cluster<T = ClusterValue> extends Watched<T> {
  /** This process's writes and calls on their way, and the last that were refused. */
  readonly writes: Watched<readonly WriteRow[]> & {
    /** How a write ended, once it has; undefined where this process cannot say. */
    lookup(attempt: string): Promise<WriteRow | undefined>
  }
}

/** A resource opened as a client. */
export type Opened<Row = any, M = {}, G extends Shape = true> = {
  readonly name: string
  /** The address of every row. */
  readonly data: Lens<any, Row, M, 'root', keyof M extends never ? 'client' : 'door', G>
  readonly at: At<any, Row, M, 'root', keyof M extends never ? 'client' : 'door', G>
  /** The servers, and this process's own links and writes (spec/CLUSTER.md). */
  readonly cluster: Cluster
  /** Ends this handle. */
  close(): Promise<boolean>
} & (keyof M extends never ? ClientWrites<Row, G> : DoorArrayWrites)

/** A stream's lens: its log, and what puts a record there. */
type NoRows = 'a stream keeps no rows (rows: false): read its log with changes()'
/** A stream's entry: its record writes a value whole, always. */
export interface StreamEntry<Row> extends Entry<Row> { readonly value: Row }
interface StreamReads<Row, One extends boolean> {
  readonly changes: ChangesOf<One, StreamEntry<Row>>
  readonly get: Steer<NoRows>
  readonly connect: Steer<NoRows>
  readonly past: Steer<NoRows>
}
/** A stream opened as a client. */
export interface OpenedStream<Row = any> {
  readonly name: string
  readonly data: StreamReads<Row, false> & { readonly [key: string]: StreamReads<Row, true> & { set(value: Row, opts?: { timeout?: Duration }): Promise<Ack> } }
  set(path: readonly [Key], value: Row, opts?: { timeout?: Duration }): Promise<Ack>
  readonly cluster: Cluster
  close(): Promise<boolean>
}

/** What a client opens, given a type: the type of the server's handle, `typeof shop`, or of a row; or nothing. `G` is its open's `rows`. */
export type ClientOf<S = any, G extends Shape | false = true> =
  IsAny<S> extends false ? [S] extends [TypedStream<infer Row>] ? OpenedStream<Row> : [S] extends [Typed<infer Row, infer M, infer H extends Shape>] ? Opened<Row, M, H> : Keeps<S, G> : Keeps<S, G>
type Keeps<Row, G extends Shape | false> = G extends Shape ? Opened<Row, {}, G> : OpenedStream<Row>
