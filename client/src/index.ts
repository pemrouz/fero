// The open (client DESIGN 2.2) and a resource's handle.
//
// `open(name, opts)` opens a resource as a client: a bare name, or `server: false`, with its
// seeds in `hosts`, or with none found through the directories `rendezvous` names (find.ts;
// `open.1`'s client half). Any other key is refused `config`, a server's options among them. The
// open puts the resource's hint on a seed's link, with `#sessions`' beside it at the client's
// first open, and resolves once both are answered: a server reached, the layout and the leaders
// learned, no rows (`open.2`'s client half).
//
// The handle is `{ name, data, set, remove, touch, batch, close }`: `data` is the root lens
// (lens.ts), `set`, `remove` and `touch` the array forms (API 3.4), `batch` several changes to one partition, all or
// none (API 3.6; batch.ts). Each open gives a handle of its own, and `close()`
// closes that one alone: it answers that handle's writes and calls in flight `closed`, and
// the resource ends at its last handle (`open.6`'s client half). `f.data.get()` and
// `f.data.connect()` read through the lens (reads.ts).
//
// The open runs on a client: the one `useClient` names for the process, or the one its third
// argument gives. A live process's is made by its first open (live.ts); the test world makes its own.
import { rule } from './rule.ts'
import { type Client } from './client.ts'
import { type OpenEvent, type Resource } from './opens.ts'
import { type LensHost, lens } from './lens.ts'
import { FeroError, refused } from './error.ts'
import { type Ack, type Handle, asHandle, ended } from './handle.ts'
import { depthOf, pathOf } from './key.ts'
import { SERVER_KEYS, badName, serverKey } from './opening.ts'
import { pastCap } from './size.ts'
import { RENDEZVOUS } from './find.ts'

/** What a client's open takes: its seeds, or the directories that find them (spec/HEAL.md 2.13). */
export interface OpenOptions { server?: false, hosts?: string | readonly string[], rendezvous?: string | readonly string[] }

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
  close(): Promise<boolean>
}

let current: Client | null = null

/**
 * Internal, not part of the API: names the process's one client, which the open runs on unless
 * given another; null takes it away. The world's runner and tests call it; app code never does.
 */
export const useClient = (client: Client | null): void => { current = client }

/** The process's one client, or null. */
export const theClient = (): Client | null => current

/** The fault an open meets with no client to run on. */
const noClient = (): Error => new Error('fero: no client runs in this process yet: pass one to open() or name it with useClient()')

/** Whether the options name a server's option (`open.1`'s half). */
const isServer = (o: Readonly<Record<string, unknown>>): boolean =>
  (o['server'] !== undefined && o['server'] !== false) || serverKey(o) !== undefined

/** A list option: one text or a list of texts, none empty; null when it is not one; empty when not given. */
const listOf = (v: unknown): string[] | null => {
  const list = v === undefined ? [] : typeof v === 'string' ? [v] : Array.isArray(v) ? v as unknown[] : null
  return list !== null && list.every((s) => typeof s === 'string' && s !== '') ? list as string[] : null
}

/** The open's options, checked: its `hosts`, empty when it finds, and its `rendezvous`; or a FeroError `config`. */
const seedsOf = (name: string, opts: unknown): { hosts: string[], rendezvous: string[] } | FeroError => {
  if (opts !== undefined && (opts === null || typeof opts !== 'object')) return refused('config', name, { detail: 'options that are not an object' })
  const o = (opts ?? {}) as Readonly<Record<string, unknown>>
  // Off, a server's option is let through and left unread.
  if (rule('open.1', () => isServer(o), false)) {
    return refused('config', name, { detail: 'a server\'s option on a client\'s open', hint: 'Open a server where it serves; a client takes hosts and server: false.' })
  }
  for (const k of Object.keys(o)) {
    if (o[k] === undefined || k === 'hosts' || k === 'rendezvous' || k === 'server' || SERVER_KEYS.includes(k)) continue
    return refused('config', name, { detail: `the option ${k}`, hint: `Leave ${k} out: a client takes hosts, rendezvous, server: false and, on Node, project.` })
  }
  const hosts = listOf(o['hosts'])
  const rendezvous = listOf(o['rendezvous'])
  if (hosts === null || (o['hosts'] !== undefined && hosts.length === 0)) {
    return refused('config', name, { detail: 'hosts that name no server', hint: 'Name a server in hosts, or leave hosts out to find one through rendezvous.' })
  }
  if (rendezvous === null || (o['rendezvous'] !== undefined && rendezvous.length === 0)) {
    return refused('config', name, { detail: 'a rendezvous that names no address', hint: `Name a directory in rendezvous, or leave it out for ${RENDEZVOUS}.` })
  }
  if (hosts.length > 0 && rendezvous.length > 0) {
    return refused('config', name, { detail: 'both hosts and rendezvous', hint: 'Name the servers in hosts, or the directories in rendezvous: not both.' })
  }
  return { hosts, rendezvous }
}

/**
 * Opens `name` as a client, on `client` or the process's client. A function gives the client once
 * the open's words are checked, so that a refused open starts none.
 */
export const open = (name: string, opts?: OpenOptions, client: Client | (() => Client) | null = current): Promise<Opened> => {
  const bad = badName(name)
  if (bad !== null) return Promise.reject(bad)
  // A name whose hint could not fit one frame, or that has no UTF-8 form, could never be sent.
  if (pastCap(name, 2, 0)) {
    return Promise.reject(refused('bad-name', name.slice(0, 64), { detail: 'a name too long for a frame, or with no UTF-8 form', hint: 'Name the resource with a shorter name of whole UTF-8 letters.' }))
  }
  const seeds = seedsOf(name, opts)
  if (seeds instanceof FeroError) return Promise.reject(seeds)
  if (client === null) return Promise.reject(noClient())
  return new Promise<Opened>((resolve, reject) => {
    const c = typeof client === 'function' ? client() : client
    const res = c.resource(name, seeds.hosts, seeds.rendezvous)
    c.listen(res, (e: OpenEvent) => {
      if (e.kind === 'failed') reject(e.error)
      // Off, the open resolves once a server's HELLO comes, before the layout is learned.
      else if (rule('open.2', () => e.kind === 'learned', true)) resolve(handleOf(c, res))
    })
  })
}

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
  const touch = (steps: readonly unknown[], opts: unknown): Handle<Ack> => asHandle(name, c.touch(holder, steps, opts))
  const host: LensHost = {
    name,
    write: (steps, verb, value, opts, assign) => {
      // A room's verbs, on a lens of one step of a resource held at depth 2 (room.ts). Any other
      // way to write a whole room, an assignment or `delete` among them, is `bad-path` at its key.
      if (assign || steps.length !== 1 || depthOf(name) !== 2) return plain(steps, verb, value, opts, assign)
      return asHandle(name, c.room(holder, steps, verb === 'set' ? 'update' : 'remove', value, opts))
    },
    touch,
    call: (steps, method, arg, opts) => asHandle(name, c.call(holder, steps, method, arg, opts)),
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
    batch: (writes, opts) => asHandle(name, c.batch(holder, writes, opts)),
    close: () => {
      // Off, the writes and calls in flight are left waiting.
      rule('open.6', () => c.answerClosed(holder))
      return Promise.resolve(c.release(holder))
    },
  }
}

export { Client } from './client.ts'
export { FeroError } from './error.ts'
export { Ack } from './handle.ts'
export { op, type Op } from './op.ts'
