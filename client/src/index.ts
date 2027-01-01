// The open (client DESIGN 2.2) and a resource's handle.
//
// `open(name, opts)` opens a resource as a client: a bare name, or `server: false`, with its
// seeds in `hosts`, or with none found through the directories `rendezvous` names (find.ts;
// `open.1`'s client half), its reading keys, `linger` and `connect` (opening.ts), and `hold`. Any
// other key is refused `config`, a server's options among them. The
// open puts the resource's hint on a seed's link, with `#sessions`' beside it at the client's
// first open, and resolves once both are answered: a server reached, the layout and the leaders
// learned, no rows (`open.2`'s client half). With `hold: 'all'` it holds the whole resource, and
// resolves once every group's first picture is in (`open.3`); with a size, the rows of ended links
// stay up to it (`share.3`). With no server within
// `connect.wait` it resolves without one (`open.4`, opens.ts).
//
// The handle is `{ name, data, at, set, remove, touch, batch, close }`: `data` is the root lens
// (lens.ts), `at(...keys)` the lens of those keys (`lens.4`), `set`, `remove` and `touch` the array
// forms (API 3.4), `batch` several changes to one partition, all or none (API 3.6; batch.ts). Each open gives a handle of its own, and `close()`
// closes that one alone: it answers that handle's writes and calls in flight `closed`, and
// the resource ends at its last handle (`open.6`'s client half). `f.data.get()` and
// `f.data.connect()` read through the lens (reads.ts).
//
// The open runs on a client: the one `useClient` names for the process, or the one its third
// argument gives. A live process's is made by its first open (live.ts); the test world makes its own.
import { on, rule } from './rule.ts'
import { type Client } from './client.ts'
import { type Cluster } from './cluster.ts'
import { type Holder, type OpenEvent, shut } from './opens.ts'
import { type LensHost, at, isPlainObject, lens, optionsOf } from './lens.ts'
import { FeroError, refused } from './error.ts'
import { type Ack, type Handle } from './handle.ts'
import { wordOf } from './unread.ts'
import { isRoom, pathOf } from './key.ts'
import { type Rows, isRows } from './shape.ts'
import { type Keys, KEYS, READING, SERVER_KEYS, badName, holdOf, serverKey } from './opening.ts'
import { RENDEZVOUS } from './find.ts'
import type { OpenOptions } from './types.ts'

/** A resource's handle, as a client holds it. */
export interface Opened {
  readonly name: string
  /** The root lens. */
  readonly data: unknown
  /** The lens of these keys, with no Proxy: `f.at(k, 'n')` is `f.data[k].n` (`lens.4`). */
  at(...keys: readonly unknown[]): unknown
  /** The array form of a write: `f.set([k, 'stock'], 4)`. */
  set(path: readonly unknown[], value: unknown, opts?: unknown): Handle<Ack>
  /** The array form of a remove: `f.remove([k])`. */
  remove(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** The array form of a touch: `f.touch([k], { ttl: '30s' })`, a row's new end, its value kept. */
  touch(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** Several changes to one partition, all or none: `f.batch([{ key: [k], value }])` (batch.ts). */
  batch(writes: readonly unknown[], opts?: unknown): Handle<Ack[]>
  /** The servers, and this process's own links and writes (spec/CLUSTER.md). */
  readonly cluster: Cluster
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

/** An option's value as a refusal shows it. */
const shown = (x: unknown): string => (typeof x === 'string' ? JSON.stringify(x.slice(0, 32)) : typeof x === 'number' ? String(x) : typeof x)

/** The call's reading keys, checked, each left out its default; or a FeroError `config`. */
const keysOf = (name: string, o: Readonly<Record<string, unknown>>): Keys | FeroError => {
  const keys = { ...KEYS }
  for (const { key, word, field, read, how } of READING) {
    const v = o[key]
    if (v === undefined) continue
    const bad = (what: string, why: string): FeroError => refused('config', name, { detail: `${what}: ${why}`, hint: `Give ${key}: { ${word} }, ${how}.` })
    const given = isPlainObject(v) ? optionsOf(v, [word]) : null
    if (given === null || typeof given === 'string') return bad(`${key} ${shown(v)}`, `it must be { ${word} }`)
    const x = given[word]
    if (x === undefined) continue
    const n = read(x, false)
    if (typeof n === 'string') return bad(`${key}.${word} ${shown(x)}`, n)
    keys[field] = n
  }
  return keys
}

/** Where a resource's servers are, checked: its `hosts`, empty when it finds, and its `rendezvous`. */
interface Found { readonly hosts: string[], readonly rendezvous: string[] }

/** The `hosts` and the `rendezvous` of an open or a drop, checked; or a FeroError `config`. */
export const hostsOf = (name: string, o: Readonly<Record<string, unknown>>): Found | FeroError => {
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

/** An open's options, checked: `rows` is null where it says nothing of them. */
interface Asked extends Found { readonly keys: Keys, readonly hold: 'all' | number, readonly rows: Rows | null }

/** The open's options, checked; or a FeroError `config`. */
const seedsOf = (name: string, opts: unknown): Asked | FeroError => {
  if (opts !== undefined && (opts === null || typeof opts !== 'object')) return refused('config', name, { detail: 'options that are not an object' })
  const o = (opts ?? {}) as Readonly<Record<string, unknown>>
  // Off, a server's option is let through and left unread.
  if (rule('open.1', () => isServer(o), false)) {
    return refused('config', name, { detail: 'a server\'s option on a client\'s open', hint: 'Open a server where it serves; a client takes hosts and server: false.' })
  }
  for (const k of Object.keys(o)) {
    if (o[k] === undefined || k === 'hosts' || k === 'rendezvous' || k === 'server' || k === 'hold' || k === 'rows' || READING.some((r) => r.key === k) || SERVER_KEYS.includes(k)) continue
    return refused('config', name, { detail: `the option ${k}`, hint: `Leave ${k} out: a client takes hosts, rendezvous, server: false, linger, connect, hold, rows and, on Node, project and memory.` })
  }
  const hold = holdOf(o['hold'])
  if (hold === null) return refused('config', name, { detail: `hold ${shown(o['hold'])}: it must be 'all' or a size from 1MB`, hint: 'Give hold: \'all\' to keep every row here, a size such as \'200MB\' to keep rows after their last link ends, for the next link to start from, or leave it out: connect() keeps what it names.' })
  if (!isRows(o['rows'])) return refused('config', name, { detail: `rows ${shown(o['rows'])}: it must be true, 'grouped' or false`, hint: 'Leave rows out: the client takes the word of the resource\'s servers.' })
  const at = hostsOf(name, o)
  if (at instanceof FeroError) return at
  const keys = keysOf(name, o)
  return keys instanceof FeroError ? keys : { ...at, keys, hold, rows: (o['rows'] ?? null) as Rows | null }
}

/**
 * Opens `name` as a client, on `client` or the process's client. A function gives the client once
 * the open's words are checked, so that a refused open starts none.
 */
export const open = (name: string, opts?: OpenOptions, client: Client | (() => Client) | null = current): Promise<Opened> => {
  const bad = badName(name)
  if (bad !== null) return Promise.reject(bad)
  const seeds = seedsOf(name, opts)
  if (seeds instanceof FeroError) return Promise.reject(seeds)
  if (client === null) return Promise.reject(noClient())
  return new Promise<Opened>((resolve, reject) => {
    const c = typeof client === 'function' ? client() : client
    const res = c.resource(name, seeds.hosts, seeds.rendezvous, seeds.keys)
    const no = c.says(res, seeds.rows, seeds.hold === 'all')
    if (no !== null) return reject(no)
    // Its whole is asked for from here, so its handle counts from here too: another's close() is not the last.
    const held = seeds.hold === 'all' ? c.hold(res, 'all') : null
    c.listen(res, (e: OpenEvent) => {
      if (e.kind === 'failed') return reject(e.error)
      // Off, the open resolves once a server's HELLO comes, before the layout is learned.
      if (!rule('open.2', () => e.kind !== 'reached', true)) return
      const go = (): void => { resolve(handleOf(c, held ?? c.hold(res, seeds.hold))) }
      // With no server found it goes on with no rows (`open.4`). Off, with a server it does too.
      if (held?.all == null || !res.learned || !rule('open.3', on, false)) return go()
      // A stop ends the whole before its pictures came: no open, and no handle left behind.
      held.all.readyPromise(undefined).then(go, (why: unknown) => {
        reject(res.closed ? shut(name) : why)
        c.release(held)
      })
    })
  })
}

/** The handle `holder` of a resource on `c`, as app code has it. */
const handleOf = (c: Client, holder: Holder): Opened => {
  const { name, holds } = holder.res
  let cluster: Cluster | null = null
  if (holder.all !== null) holder.all.opening = false
  const given = <T>(r: Handle<T> | Error, verb: string, steps: readonly unknown[], assigned = false): Handle<T> => c.unread.given(r, name, verb, steps, assigned)
  const plain = (steps: readonly unknown[], verb: 'set' | 'remove', value: unknown, opts: unknown, assign: boolean): unknown => {
    const r = c.write(holder, steps, verb === 'set' ? 'update' : 'remove', value, opts)
    if (assign && r instanceof FeroError) throw r
    return given(r, verb, steps, assign)
  }
  const touch = (steps: readonly unknown[], opts: unknown): Handle<Ack> => given(c.touch(holder, steps, opts), 'touch', steps)
  const host: LensHost = {
    name,
    // A client holds every row on purpose while an open's hold: 'all' does (line.2).
    get every() { return [...holds].some((h) => h.all?.ended === false) },
    write: (steps, verb, value, opts, assign) => {
      // A room's verbs, on its lens (room.ts). Any other way to write a whole room, an assignment
      // or `delete` among them, is `bad-path` at its key.
      if (assign || !isRoom(holder.res, steps)) return plain(steps, verb, value, opts, assign)
      return given(c.room(holder, steps, verb === 'set' ? 'update' : 'remove', value, opts), verb, steps)
    },
    touch,
    call: (steps, method, arg, opts) => given(c.call(holder, steps, method, arg, opts), wordOf(method), steps),
    get: (steps, args) => c.get(holder, steps, args),
    connect: (steps, args) => c.connect(holder, steps, args),
    changes: (steps, args) => c.changes(holder, steps, args),
    past: (steps, args) => c.past(holder, steps, args),
  }
  const write = (path: unknown, verb: 'set' | 'remove', value: unknown, opts: unknown): Handle<Ack> => {
    const steps = pathOf(name, path)
    // The array form is never a room's verb: `f.set([room], v)` is `bad-path` at its key.
    return steps instanceof FeroError ? given<Ack>(steps, verb, []) : plain(steps, verb, value, opts, false) as Handle<Ack>
  }
  return {
    name,
    data: lens(host, []),
    get cluster() { return cluster ??= c.cluster(holder) },
    at: (...keys) => at(host, [], keys),
    set: (path, value, opts) => write(path, 'set', value, opts),
    remove: (path, opts) => write(path, 'remove', undefined, opts),
    touch: (path, opts) => {
      const steps = pathOf(name, path)
      return steps instanceof FeroError ? given<Ack>(steps, 'touch', []) : touch(steps, opts)
    },
    batch: (writes, opts) => given(c.batch(holder, writes, opts), 'batch', []),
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
