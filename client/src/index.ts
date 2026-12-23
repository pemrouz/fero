// The open (client DESIGN 2.2; 2.12 picks 3, 5 and 6) and a resource's handle.
//
// `open(name, opts)` opens a resource as a client: a bare name, or `server: false`, with its
// seeds in `hosts` (`open.1`'s client half). A server's option (pick 5's list) is refused
// `config`, and so is any key but `server: false` and `hosts` (2.11). The open puts the
// resource's hint on a seed's link, with `#sessions`' beside it at the client's first open, and
// resolves once both are answered: a server reached, the layout and the leaders learned, no
// rows (`open.2`'s client half).
//
// The handle is `{ name, data, set, remove, touch, batch, destroy }`: `data` is the root lens
// (lens.ts), `set`, `remove` and `touch` the array forms (API 3.4), `batch` several changes to one partition, all or
// none (API 3.6; batch.ts). Each open gives a handle of its own, and `destroy()`
// closes that one alone: it answers that handle's writes and calls in flight `destroyed`, and
// the resource ends at its last handle (`open.6`'s client half). `f.data.get()` and
// `f.data.connect()` read through the lens (select.ts).
//
// The open runs on a client: the one `useClient` names for the process, or the one its third
// argument names. Nothing live makes one in C4 (pick 3): the world's runner will from C6, and
// sockets in world.ts from slice 1b; a test passes its own.
import { rule } from './rule.ts'
import { type Client, type OpenEvent, type Resource } from './client.ts'
import { type LensHost, lens } from './lens.ts'
import { FeroError, refused } from './error.ts'
import { type Ack, type Handle, ended } from './handle.ts'
import { depthOf } from './key.ts'
import { pastCap } from './size.ts'

/** A server's options: on a client's open, each is refused `config` (`open.1`'s half). */
const SERVER_KEYS = new Set(['listen', 'dir', 'data', 'methods', 'validation', 'schema', 'rules', 'load', 'rows', 'shape'])

/** What a client's open takes in slice 1. */
export interface OpenOptions { server?: false, hosts?: string | readonly string[] }

/** A resource's handle, as a client holds it. */
export interface Opened {
  readonly name: string
  /** The root lens. */
  readonly data: unknown
  /** The array form of a write: `f.set([k, 'stock'], 4)`. */
  set(path: readonly unknown[], value: unknown, opts?: unknown): Handle<Ack>
  /** The array form of a remove: `f.remove([k])`. */
  remove(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** The array form of a touch: `f.touch([k], { ttl: '30s' })`, a row's new end, its value kept. */
  touch(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** Several changes to one partition, all or none: `f.batch([{ key: [k], value }])` (batch.ts). */
  batch(writes: readonly unknown[], opts?: unknown): Handle<Ack[]>
  /** Ends this handle. Gives true the first time. */
  destroy(): Promise<boolean>
}

let current: Client | null = null

/**
 * Internal, not part of the API: names the process's one client, which the open runs on unless
 * given another; null takes it away. The world's runner and tests call it; app code never does.
 */
export const useClient = (client: Client | null): void => { current = client }

/** The fault an open meets with no client to run on. */
const noClient = (): Error => new Error('fero: no client runs in this process yet: pass one to open() or name it with useClient()')

/** Whether the options name a server's option (`open.1`'s half). */
const isServer = (o: Readonly<Record<string, unknown>>): boolean =>
  Object.keys(o).some((k) => SERVER_KEYS.has(k) || (k === 'server' && o[k] !== false))

/** The open's options, checked: its seeds, or a FeroError `config`. */
const seedsOf = (name: string, opts: unknown): string[] | FeroError => {
  if (opts !== undefined && (opts === null || typeof opts !== 'object')) return refused('config', name, { detail: 'options that are not an object' })
  const o = (opts ?? {}) as Readonly<Record<string, unknown>>
  // Off, a server's option is let through and left unread.
  if (rule('open.1', () => isServer(o), false)) {
    return refused('config', name, { detail: 'a server\'s option on a client\'s open', hint: 'Open a server where it serves; a client takes hosts and server: false.' })
  }
  for (const k of Object.keys(o)) {
    if (k === 'hosts' || k === 'server' || SERVER_KEYS.has(k)) continue
    const hint = k === 'rendezvous' ? 'Name the servers in hosts: the directory is not built yet.' : `Leave ${k} out: a client takes hosts and server: false.`
    return refused('config', name, { detail: `the option ${k}`, hint })
  }
  const hosts = o['hosts']
  const seeds = typeof hosts === 'string' ? [hosts] : Array.isArray(hosts) ? hosts as unknown[] : []
  if (seeds.length === 0 || !seeds.every((s) => typeof s === 'string' && s !== '')) {
    return refused('config', name, { detail: 'no hosts', hint: 'Name a server in hosts: a client finds its servers there.' })
  }
  return seeds as string[]
}

/** Opens `name` as a client, on `client` or the process's client. */
export const open = (name: string, opts?: OpenOptions, client?: Client): Promise<Opened> => {
  const c = client ?? current
  if (c === null) return Promise.reject(noClient())
  if (typeof name !== 'string' || name === '' || name.startsWith('#')) {
    return Promise.reject(refused('bad-name', String(name), { detail: 'a name that is empty or starts with #', hint: 'Name the resource: a name that starts with # is fero\'s own.' }))
  }
  // A name whose hint could not fit one frame, or that has no UTF-8 form, could never be sent.
  if (pastCap(name, 2, 0)) {
    return Promise.reject(refused('bad-name', name.slice(0, 64), { detail: 'a name too long for a frame, or with no UTF-8 form', hint: 'Name the resource with a shorter name of whole UTF-8 letters.' }))
  }
  const seeds = seedsOf(name, opts)
  if (seeds instanceof FeroError) return Promise.reject(seeds)
  return new Promise<Opened>((resolve, reject) => {
    const res = c.resource(name, seeds)
    c.listen(res, (e: OpenEvent) => {
      if (e.kind === 'failed') reject(e.error)
      // Off, the open resolves once a server's HELLO comes, before the layout is learned.
      else if (rule('open.2', () => e.kind === 'learned', true)) resolve(handleOf(c, res))
    })
  })
}

/** A path for the array forms: an array, else `bad-path`. */
const pathOf = (name: string, path: unknown): readonly unknown[] | FeroError =>
  Array.isArray(path) ? path : refused('bad-path', name, { detail: 'a path that is not an array', hint: 'Give the path as an array: f.set([k, \'field\'], v).' })

/** A resource's handle on `c`. */
const handleOf = (c: Client, res: Resource): Opened => {
  const name = res.name
  const holder = c.hold(res)
  const plain = (steps: readonly unknown[], verb: 'set' | 'remove', value: unknown, opts: unknown, assign: boolean): unknown => {
    const r = c.write(holder, steps, verb === 'set' ? 'update' : 'remove', value, opts, undefined, undefined, assign)
    if (!(r instanceof FeroError)) return r
    if (assign) throw r
    return ended(name, false, r)
  }
  const touch = (steps: readonly unknown[], opts: unknown): Handle<Ack> => {
    const r = c.touch(holder, steps, opts)
    return (r instanceof FeroError ? ended(name, false, r) : r) as Handle<Ack>
  }
  const host: LensHost = {
    name,
    write: (steps, verb, value, opts, assign) => {
      // A room's verbs, on a lens of one step of a resource held at depth 2 (room.ts). Any other
      // way to write a whole room, an assignment or `delete` among them, is `bad-path` at its key.
      if (assign || steps.length !== 1 || depthOf(name) !== 2) return plain(steps, verb, value, opts, assign)
      const r = c.room(holder, steps, verb === 'set' ? 'update' : 'remove', value, opts)
      return r instanceof FeroError ? ended(name, false, r) : r
    },
    touch: (steps, opts) => touch(steps, opts),
    call: (steps, method, arg, opts) => {
      const r = c.call(holder, steps, method, arg, opts)
      return r instanceof FeroError ? ended(name, false, r) : r
    },
    get: (steps, args) => c.get(holder, steps, args),
    connect: (steps, args) => c.connect(holder, steps, args),
  }
  const write = (path: unknown, verb: 'set' | 'remove', value: unknown, opts: unknown): Handle<Ack> => {
    const steps = pathOf(name, path)
    // The array form is never a room's verb: `f.set([room], v)` is `bad-path` at its key.
    return (steps instanceof FeroError ? ended(name, false, steps) : plain(steps, verb, value, opts, false)) as Handle<Ack>
  }
  return {
    name,
    data: lens(host, []),
    set: (path, value, opts) => write(path, 'set', value, opts),
    remove: (path, opts) => write(path, 'remove', undefined, opts),
    touch: (path, opts) => {
      const steps = pathOf(name, path)
      return steps instanceof FeroError ? ended(name, false, steps) : touch(steps, opts)
    },
    batch: (writes, opts) => {
      const r = c.batch(holder, writes, opts)
      return r instanceof FeroError ? ended(name, false, r) : r
    },
    destroy: () => {
      // Off, the writes and calls in flight are left waiting.
      rule('open.6', () => c.answerDestroyed(holder))
      return Promise.resolve(c.release(holder))
    },
  }
}

export { Client } from './client.ts'
export { FeroError } from './error.ts'
export { Ack } from './handle.ts'
export { op, type Op } from './op.ts'
