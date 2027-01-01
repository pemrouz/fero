// What an app sees of a resource's servers, and of what its own process has open there:
// `f.cluster` (client DESIGN 2.32; spec/CLUSTER.md).
//
// A client knows all of it already: its routes (route.ts), its connections (link.ts), its open links
// (reads.ts, logs.ts) and its attempts (attempts.ts). So nothing is kept twice. A value is made from
// them when it is read, and is the same object until a `Pulse` has beaten since and the value made
// anew differs (`cluster.1`). Each place where one of them changes beats the pulse: a count, and a
// microtask where someone listens.
//
// What is kept is how the writes ended that did not simply commit (`cluster.4`): the last 100.
import { on, rule } from './rule.ts'
import { type Attempt } from './attempt.ts'
import { type Callback, type LinkArgs, call, linkArgs } from './connect.ts'
import { type Step } from './codec/change.ts'
import { freeze } from './data.ts'
import { listen } from './ends.ts'
import { FeroError, attemptText, refused, streamHex } from './error.ts'
import { type Printer } from './fault.ts'
import { Ack } from './handle.ts'
import { type Holder, type Resource } from './opens.ts'
import type { ClusterValue, OpenLink, WriteRow } from './types.ts'

// ---- When something changed ----

/** How often something changed, and who is told: once, a microtask after, for all that changed before it. */
export class Pulse {
  beats = 0
  readonly #told = new Set<() => void>()
  #due = false

  beat(): void {
    this.beats++
    if (this.#told.size === 0 || this.#due) return
    this.#due = true
    queueMicrotask(() => {
      this.#due = false
      for (const fn of [...this.#told]) fn()
    })
  }

  /** `fn` is told from now on, until the drop it gives is called. */
  listen(fn: () => void): () => void {
    this.#told.add(fn)
    return () => { this.#told.delete(fn) }
  }
}

/** Whether `a` and `b`, values as they are shown here, say the same. */
const alike = (a: unknown, b: unknown): boolean => {
  if (a === b) return true
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return false
    for (let i = 0; i < a.length; i++) if (!alike(a[i], b[i])) return false
    return true
  }
  for (const k in a) if (!alike((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k])) return false
  return Object.keys(a).length === Object.keys(b).length
}

/** A value made as it is read: the same object while its pulse is still, or what is made anew is what it was. */
class Kept<T extends object> {
  readonly #pulse: Pulse
  readonly #make: () => T
  #at = -1
  #value: T | null = null

  constructor(pulse: Pulse, make: () => T) {
    this.#pulse = pulse
    this.#make = make
  }

  read(): T {
    if (this.#value === null || this.#at !== this.#pulse.beats) {
      this.#at = this.#pulse.beats
      const made = this.#make()
      if (this.#value !== null && alike(made, this.#value)) return this.#value
      // Off, the one object is changed in place.
      this.#value = rule('cluster.1', on, false) ? freeze(made) : Object.assign(this.#value ?? made, made)
    }
    return this.#value
  }
}

// ---- What is shown ----

/** One link or reader that is open, as its owner lists it. */
export interface OpenAt { readonly path: readonly Step[], readonly kind: OpenLink['kind'], readonly since: number }

/** What tells one path and kind from another, and sorts them: most paths are one step. */
const textOf = ({ path, kind }: OpenAt): string => (path.length === 1 ? `["${path[0] as string}"]` : JSON.stringify(path)) + kind

/** Each path once for each kind, in the order of the paths' texts (`cluster.3`). */
const counted = (all: Iterable<OpenAt>): OpenLink[] => {
  const by = new Map<string, { -readonly [K in keyof OpenLink]: OpenLink[K] }>()
  for (const x of all) {
    const text = textOf(x), had = by.get(text)
    if (had === undefined) by.set(text, { path: x.path, kind: x.kind, count: 1, since: x.since })
    else {
      // Off, a path is counted once however many are open.
      had.count = rule('cluster.3', () => had.count + 1, 1)
      had.since = Math.min(had.since, x.since)
    }
  }
  return [...by.keys()].sort().map((text) => by.get(text) as OpenLink)
}

// ---- How the writes ended ----

/** How many writes that did not simply commit are kept for a resource. */
const ENDED_MOST = 100

const keyOf = (a: Attempt, error: FeroError | null): readonly string[] => [...error?.key ?? a.key].map(String)

const rowOf = (a: Attempt, state: WriteRow['state'], error: FeroError | null = null, version?: string): WriteRow => freeze({
  attempt: attemptText(a.name), key: keyOf(a, error), state,
  ...(a.method === undefined ? {} : { method: a.method }), ...(error === null ? {} : { code: error.code }), ...(version === undefined ? {} : { version }),
})

/** The writes of a client as its apps see them: what the attempts tell it, and who asked how one ends. */
export class Outcomes {
  readonly pulse = new Pulse()
  /** Each resource's, by attempt, the oldest first. */
  readonly #ended = new Map<string, Map<string, WriteRow>>()
  readonly #asked = new Map<Attempt, ((row: WriteRow) => void)[]>()

  /**
   * `a` ended: its caller was told `value`, or was told before that nobody could say (`a.told`). With
   * no value it is a call asked anew, whose next attempt tells its caller (`methods.11`).
   */
  ended(a: Attempt, ok: boolean, value: unknown): void {
    this.pulse.beat()
    const simply = (ok && a.told === null) || (!ok && value === null)
    if (simply && this.#asked.size === 0) return
    const error = value instanceof FeroError ? value : null
    const row = ok ? rowOf(a, 'committed', null, value instanceof Ack ? value.version : undefined) : rowOf(a, error?.outcome === 'refused' ? 'refused' : 'unknown', error)
    for (const fn of this.#asked.get(a) ?? []) fn(row)
    this.#asked.delete(a)
    // Off, a refused write is forgotten as it ends.
    if (simply || !rule('cluster.4', on, false)) return
    let of = this.#ended.get(a.resource)
    if (of === undefined) this.#ended.set(a.resource, of = new Map())
    of.set(row.attempt, row)
    if (of.size > ENDED_MOST) for (const first of of.keys()) return void of.delete(first)
  }

  /** The writes of `resource` that are not committed: those that ended, then those on their way, the oldest first. */
  rows(resource: string, open: readonly Attempt[]): WriteRow[] {
    const rows = [...this.#ended.get(resource)?.values() ?? []].filter((r) => r.state !== 'committed')
    for (const a of open) if (shows(a, resource)) rows.push(a.told === null ? rowOf(a, 'pending') : rowOf(a, 'unknown', a.told))
    return rows
  }

  /** How `attempt` of `resource` ended, once it has; undefined where this process cannot say. */
  lookup(resource: string, attempt: string, open: readonly Attempt[]): Promise<WriteRow | undefined> {
    const row = this.#ended.get(resource)?.get(attempt)
    const a = row === undefined ? open.find((b) => shows(b, resource) && attemptText(b.name) === attempt) : undefined
    if (a === undefined) return Promise.resolve(row)
    return new Promise((ok) => { this.#asked.set(a, [...this.#asked.get(a) ?? [], ok]) })
  }

  /** `resource` ended at its last handle: how its writes ended goes with it. */
  closed(resource: string): void { this.#ended.delete(resource) }
}

/** Whether `a` is an app's write or call of `resource`: a deriver's bare mark is none. */
const shows = (a: Attempt, resource: string): boolean => a.resource === resource && a.kind !== 'mark'

// ---- The handle's part ----

/** What a handle's `cluster` is made from: its client. */
export interface ClusterHost {
  /** Beats as the servers, the connections or the open links change. */
  readonly pulse: Pulse
  readonly outcomes: Outcomes
  session(): bigint
  /** The attempts not ended, in the order made. */
  open(): readonly Attempt[]
  /** The servers it has a connection to now. */
  peers(): string[]
  /** `res`'s links and readers that are open. */
  opened(res: Resource): Iterable<OpenAt>
  /** A listener came, or went: an open one keeps the process as a link does. */
  listening(by: 1 | -1): void
  readonly print: Printer
}

const made = (c: ClusterHost, res: Resource): ClusterValue => {
  const { routes } = res
  // Off, what no server has said yet reads as empty.
  const unsaid = <T>(empty: T): T | undefined => rule('cluster.2', () => undefined, empty)
  return {
    id: routes === null ? unsaid('') : [...res.id].map((b) => b.toString(16).padStart(2, '0')).join(''),
    me: { id: streamHex(c.session()), role: 'client', peers: c.peers() },
    members: routes === null ? unsaid([]) : [...new Set(routes.all())],
    groups: routes === null ? unsaid({}) : Object.fromEntries(routes.groups().map((g) => [g, { leader: routes.leader(g), voters: [...routes.members(g)] }])),
    links: counted(c.opened(res)),
  }
}

/** One live value: `value`, and `connect(fn)` (spec/CLUSTER.md pick 7). */
class Live<T extends object> {
  readonly #host: ClusterHost
  readonly #holder: Holder
  readonly #pulse: Pulse
  readonly #kept: Kept<T>
  readonly #name: string

  constructor(host: ClusterHost, holder: Holder, name: string, pulse: Pulse, make: () => T) {
    this.#host = host
    this.#holder = holder
    this.#pulse = pulse
    this.#kept = new Kept(pulse, make)
    this.#name = name
  }

  /** What it is now: frozen, and the same object until something changes. */
  get value(): T {
    const { res, closed } = this.#holder
    if (closed) throw refused('ended', res.name, { detail: `a read of ${this.#name}.value after close()`, hint: 'Read it while the handle is open.' })
    return this.#kept.read()
  }

  /** `fn` is given the value a microtask from now, then after each change, until `disconnect()`, its `signal`, its `until` or `close()`. */
  connect(fn: (value: T) => void, opts?: unknown): { readonly disconnect: () => void } {
    const { name } = this.#holder.res
    const args = linkArgs(name, [fn, opts])
    if (args instanceof FeroError) throw args
    if (args.fn === null) throw refused('bad-arg', name, { detail: `${this.#name}.connect() given no callback`, hint: `Pass it a function: ${this.#name}.connect((now) => ...). For the value now, read ${this.#name}.value.` })
    if (this.#holder.closed) throw refused('closed', name, { detail: `${this.#name}.connect() after close()` })
    return { disconnect: this.#watch(args) }
  }

  #watch({ fn, signal, until }: LinkArgs): () => void {
    let last: T | null = null, ended = false, unlisten = (): void => {}
    const host = this.#host
    const end = (): void => {
      if (ended) return
      ended = true
      unhear()
      unlisten()
      host.listening(-1)
    }
    const look = (): void => {
      if (ended) return
      if (this.#holder.closed) return end()
      const now = this.#kept.read()
      if (now === last) return
      last = now
      call(fn as Callback, now, undefined as never, host.print)
    }
    const unhear = this.#pulse.listen(look)
    host.listening(1)
    unlisten = listen(signal, until, end) ?? unlisten
    queueMicrotask(look)
    return end
  }
}

/** A handle's `cluster.writes` (`cluster.4`). */
export class Writes extends Live<readonly WriteRow[]> {
  readonly #ask: (attempt: string) => Promise<WriteRow | undefined>

  constructor(host: ClusterHost, holder: Holder) {
    const { name } = holder.res
    super(host, holder, 'f.cluster.writes', host.outcomes.pulse, () => host.outcomes.rows(name, host.open()))
    this.#ask = (attempt) => holder.closed
      ? Promise.reject(refused('closed', name, { detail: 'f.cluster.writes.lookup() after close()' }))
      : host.outcomes.lookup(name, attempt, host.open())
  }

  /** How the write of `attempt`, an error's or an answer's, ended, once it has; undefined where this process cannot say. */
  lookup(attempt: string): Promise<WriteRow | undefined> { return this.#ask(attempt) }
}

/** A handle's `cluster`. */
export class Cluster extends Live<ClusterValue> {
  /** This process's writes that are not committed. */
  readonly writes: Writes

  constructor(host: ClusterHost, holder: Holder) {
    super(host, holder, 'f.cluster', host.pulse, () => made(host, holder.res))
    this.writes = new Writes(host, holder)
  }
}
