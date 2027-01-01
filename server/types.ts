// What TypeScript knows of `fero` on Node (spec/TYPES.md): a client's calls (client/src/types.ts), and
// a server's here. Types alone, no code; index.ts gives them to the open.
//
// TypeScript works out a type argument or is given it, never half of each in one call. So a server
// with methods says its row by `fero.of<Row>()(name, { methods })`, and `fero<Row>(name, { methods })`
// is refused, naming that form.
import type { Ack, ArrayWrites, ClientOf, Duration, Entry, Key, Methods, NoClash, OpenOptions, Steer, Typed, TypedStream } from '../client/src/types.ts'
import type { ServerData } from './backing.ts'
import type { spawn } from './spawn.ts'
import type { world } from './test-world/world.ts'

/** What this process runs with, which any open may give (spec/CONFIG.md). */
interface Process { project?: string, me?: number, rendezvous?: string | readonly string[] }

/** A client's open on Node. */
export type ClientOpts = OpenOptions & Pick<Process, 'project'>

/** A server's open, but for its methods. */
interface Serves<Row> extends Process {
  server?: true
  hosts?: string | readonly string[]
  dir?: string
  listen?: boolean
  copies?: 1 | 3 | 5
  standbys?: number
  'deliver.wait.ms'?: number
  'link.threads'?: number
  'spin.us'?: number
  'write.grant'?: number
  /**
   * Says which writes this resource takes (spec/RULES.md): `next` is the row as the write would
   * leave it, none for a remove; `now` the row it lands on, none for a new one. `true` takes it, a
   * text refuses it and is the reason its writer reads.
   */
  check?: (next: Row | undefined, now: Row | undefined) => boolean | string
  /** false: a stream, whose records are logged and sent on, and kept as no rows. */
  rows?: boolean
}
declare const givenByDerive: unique symbol
/** A record a deriver is given, as `changes()` gives one: `value` is the row where the record wrote one whole. */
export interface Derived<Row = any> extends Entry<Row> { readonly [givenByDerive]: true }
/** A deriver's write says which record it is of, and so counts once. */
interface Marked { from?: Derived }
/** A deriver that runs. */
export interface Runner {
  /** Records read and not yet given to its function. */
  readonly lag: number
  /** Ends it; resolves once it has ended. */
  stop(): Promise<void>
}

/** A resource opened as a server. `typeof` it types a client: `fero<typeof shop>('shop')`. */
export interface Served<Row = any, M = {}> extends Typed<Row, M>, ArrayWrites<Row, Marked> {
  readonly data: ServerData<Row>
  /** Ends this handle, and its process's server with the last. */
  close(): Promise<boolean>
}

/** A stream opened as a server. */
export interface ServedStream<Row = any> extends TypedStream<Row> {
  set(path: readonly [Key], value: Row, opts?: { timeout?: Duration } & Marked): Promise<Ack>
  readonly data: Steer<'a stream keeps no rows (rows: false): a client reads its log with changes()'>
  close(): Promise<boolean>
}

/** The methods a server was given: with none, `M` is its bound, any name. */
type Given<M> = string extends keyof M ? {} : M

/** `derive(source, target, fn)`: `fn` once for each record of `source`, giving its write to `target`. */
type Derive = <Row>(source: Typed<Row> | TypedStream<Row>, target: Typed | TypedStream, fn: (e: Derived<Row>) => unknown, opts?: { name?: string, from?: 'earliest' }) => Runner

export interface Fero {
  /** A client: `S` the type of the server's handle, `typeof shop`, or of a row. */
  <S = any>(name: string, opts?: ClientOpts): Promise<ClientOf<S>>
  /** A server of a stream. */
  <Row = any>(name: string, opts: Serves<Row> & { rows: false, methods?: never }): Promise<ServedStream<Row>>
  /** A server. */
  <Row = any>(name: string, opts: Serves<Row> & { methods?: Steer<'fero.of<Row>()(name, { methods }) types both the rows and the methods'> }): Promise<Served<Row>>
  /** A server with methods. */
  <M extends Methods, Row = any>(name: string, opts: Serves<Row> & { methods: M & NoClash<M> }): Promise<Served<Row, M>>
  /** `fero.of<Row>()(name, { methods })`: a server whose rows are `Row`, its methods' types worked out. */
  of<Row>(): <M extends Methods<Row>>(name: string, opts: Serves<Row> & { methods?: M & NoClash<M> }) => Promise<Served<Row, Given<M>>>
  spawn: typeof spawn
  derive: Derive
  /** The clock, in milliseconds since 1970: a test world's under one. */
  now(): number
  /** A new id, as text to use as a row's key. */
  id(): string
  /** A test's own world: one server and its clients in this process, in memory, on a time the test moves (spec/WORLD.md). */
  world: typeof world
}
